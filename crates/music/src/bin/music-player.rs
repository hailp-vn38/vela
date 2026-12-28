//! Trình phát nhạc chạy làm tiến trình con, dành cho chương trình không viết bằng Rust.
//!
//! `music-player [thư-mục-cache]`
//!
//! - stdin: mỗi dòng một lệnh JSON, xem [`Command`]. Đóng stdin thì chương trình thoát.
//! - stdout: PCM S16LE, 48 kHz, mono. Bên đọc quyết định nhịp phát: ngừng đọc là nhạc ngừng.
//! - stderr: mỗi dòng một sự kiện JSON, xem [`Event`]. Dòng không bắt đầu bằng `{` là log.
//!
//! `music-player --picture <url> <tệp>`: chỉ tải một ảnh JPEG, cắt vuông rồi ghi điểm ảnh thô, xong thì thoát.
//! Mã thoát khác 0 là không có ảnh, khi đó không để lại tệp nào mang tên đã cho.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, Write},
    os::fd::AsFd,
    path::{Path, PathBuf},
    process::exit,
    sync::{Arc, Mutex},
    time::Duration,
};

use music::{
    Catalog, Item, MusicCommand, MusicEvent, MusicIo, PlayFailure, PlaybackClock, SearchKind,
    Sleeve, Target, Track,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// Cạnh ảnh bìa. Bên đọc dùng cùng số này (`PLAYER_COVER` trong `player.h`).
const COVER_SIDE: usize = 292;
/// Cạnh ảnh trên kệ (`CATALOG_ART` trong `music_catalog.h`).
const ART_SIDE: usize = 320;
/// Cạnh ảnh của `--picture` (`ALBUM_SIDE` trong `album.h`).
const PICTURE_SIDE: usize = 720;
const PICTURE_TIMEOUT: Duration = Duration::from_secs(60);
/// Một danh sách chỉ trả ngần này bài.
const MAX_TRACKS: usize = 50;
const EXPLORE_TIMEOUT: Duration = Duration::from_secs(60);
const OPEN_TIMEOUT: Duration = Duration::from_secs(20);
const COVER_TIMEOUT: Duration = Duration::from_secs(15);
/// Quá số này thì quên hết: bìa chỉ cần cho các bài vừa tìm.
const MAX_COVERS: usize = 1000;

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum Command {
    Search {
        query: String,
    },
    /// Các bài hợp nghe tiếp sau bài `id`.
    Radio {
        id: String,
    },
    /// Nội dung màn Khám phá, kèm ảnh bìa.
    Explore,
    /// Các bài của một danh sách mà `explore` đã trả về.
    Open {
        kind: Kind,
        id: String,
    },
    /// Lời của một bài. `seconds` phải là độ dài thật, để chọn đúng bản thu.
    Lyrics {
        id: String,
        title: String,
        artist: String,
        seconds: u64,
    },
    /// `at`: giây.
    Play {
        id: String,
        #[serde(default)]
        at: u64,
    },
    Pause,
    Resume,
    /// `at`: giây, có thể lẻ.
    Seek {
        at: f64,
    },
    Stop,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Playlist,
    Album,
    Artist,
}

/// `id` là bài mà sự kiện nói tới, để bên nhận bỏ qua sự kiện của bài cũ.
#[derive(Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum Event<'a> {
    Results {
        query: &'a str,
        tracks: Vec<Found>,
    },
    Started {
        id: &'a str,
        seconds: u64,
    },
    Buffering {
        id: &'a str,
        on: bool,
    },
    Radio {
        id: &'a str,
        tracks: Vec<Found>,
    },
    /// `picks` và `chart` có sẵn bài; các danh sách khác thì gửi lệnh `open`.
    Explore {
        picks: Box<Shelved>,
        chart: Box<Shelved>,
        lists: Vec<Shelved>,
        artists: Vec<Shelved>,
    },
    Page {
        id: &'a str,
        tracks: Vec<Found>,
    },
    /// Mỗi lần số giây đổi: đang phát, hoặc vừa tua. `ms`: vị trí chính xác, tính bằng mili giây.
    Position {
        id: &'a str,
        at: u64,
        ms: u64,
    },
    Ended {
        id: &'a str,
    },
    /// Không có lời thì `lines` rỗng. `timed`: các câu có mốc thời gian.
    Lyrics {
        id: &'a str,
        timed: bool,
        lines: Vec<Line>,
    },
    /// Bìa của bài đang mở đã nằm ở `path`: 292×292 điểm, mỗi điểm 4 byte B, G, R, 0xff.
    /// Bìa sau ghi đè lên cùng tệp. Không tải được thì không có sự kiện này.
    Cover {
        id: &'a str,
        path: &'a Path,
    },
    Failed {
        id: &'a str,
        reason: String,
    },
    /// Lệnh sai, hoặc `search`, `radio`, `explore`, `open`, `lyrics` hỏng: tên lệnh đứng đầu `message`.
    Error {
        message: String,
    },
}

#[derive(Serialize)]
struct Found {
    id: String,
    title: String,
    artist: String,
    seconds: Option<u64>,
}

/// `at`: mili giây; `text` rỗng là đoạn dạo nhạc.
#[derive(Serialize)]
struct Line {
    at: u64,
    text: String,
}

/// Một bìa trên kệ. `art`: ảnh 320×320, mỗi điểm 4 byte B, G, R, 0xff; `color`: màu nền hợp với ảnh.
#[derive(Serialize)]
struct Shelved {
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    id: String,
    title: String,
    subtitle: String,
    art: Option<PathBuf>,
    color: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tracks: Vec<Found>,
}

impl Shelved {
    fn new(sleeve: Sleeve, tracks: Vec<Found>) -> Self {
        let (kind, id) = match sleeve.target {
            Target::Playlist(id) => (Some(Kind::Playlist), id),
            Target::Album(id) => (Some(Kind::Album), id),
            Target::Artist(id) => (Some(Kind::Artist), id),
            Target::Home | Target::Charts => (None, String::new()),
        };
        let (art, color) = sleeve.art.unzip();
        Self {
            kind,
            id,
            title: sleeve.title,
            subtitle: sleeve.subtitle,
            art,
            color,
            tracks,
        }
    }
}

impl From<Track> for Found {
    fn from(track: Track) -> Self {
        Self {
            id: track.id.0,
            title: track.title,
            artist: track.artists.join(", "),
            seconds: track.duration.map(|duration| duration.as_secs()),
        }
    }
}

fn emit(event: &Event) {
    if let Ok(line) = serde_json::to_string(event) {
        eprintln!("{line}");
    }
}

/// Bài được yêu cầu gần nhất.
#[derive(Default)]
struct Current {
    generation: u64,
    id: String,
    /// Bài và số giây đã báo.
    shown: (u64, u64),
}

impl Current {
    fn command(&mut self, command: Command) -> Option<MusicCommand> {
        Some(match command {
            Command::Search { .. }
            | Command::Radio { .. }
            | Command::Explore
            | Command::Open { .. }
            | Command::Lyrics { .. } => return None,
            Command::Play { id, at } => {
                self.generation += 1;
                self.id = id;
                MusicCommand::Play {
                    generation: self.generation,
                    track: self.id.clone().into(),
                    at: Duration::from_secs(at),
                }
            }
            Command::Pause => MusicCommand::Pause,
            Command::Resume => MusicCommand::Resume,
            Command::Seek { at } => {
                MusicCommand::Seek(Duration::try_from_secs_f64(at).unwrap_or_default())
            }
            Command::Stop => MusicCommand::Stop,
        })
    }

    /// `None`: sự kiện của bài đã bị thay.
    fn event(&self, event: MusicEvent) -> Option<Event<'_>> {
        let id = self.id.as_str();
        let (generation, event) = match event {
            MusicEvent::Started {
                generation,
                duration,
            } => (
                generation,
                Event::Started {
                    id,
                    seconds: duration.as_secs(),
                },
            ),
            MusicEvent::Buffering { generation, on } => (generation, Event::Buffering { id, on }),
            MusicEvent::Ended { generation } => (generation, Event::Ended { id }),
            MusicEvent::Failed { generation, reason } => (
                generation,
                Event::Failed {
                    id,
                    reason: match reason {
                        PlayFailure::NotPlayable(message) => message,
                        PlayFailure::NeedsAccount => "needs account".into(),
                        PlayFailure::Forbidden => "forbidden".into(),
                        PlayFailure::Network => "network".into(),
                        PlayFailure::NoOutput => "no output".into(),
                    },
                },
            ),
        };
        (generation == self.generation).then_some(event)
    }

    fn position(&mut self, clock: &PlaybackClock) -> Option<Event<'_>> {
        let now = (self.generation, clock.position.as_secs());
        if clock.generation != self.generation || self.shown == now {
            return None;
        }
        self.shown = now;
        let late = if clock.playing {
            clock.at.elapsed()
        } else {
            Duration::ZERO
        };
        Some(Event::Position {
            id: &self.id,
            at: now.1,
            ms: (clock.position + late).as_millis() as u64,
        })
    }
}

/// Địa chỉ ảnh bìa của các bài đã trả về, theo id.
#[derive(Clone, Default)]
struct Covers(Arc<Mutex<HashMap<String, String>>>);

impl Covers {
    fn found(&self, track: Track) -> Found {
        if let (Some(url), Ok(mut urls)) = (&track.cover_url, self.0.lock()) {
            if urls.len() >= MAX_COVERS {
                urls.clear();
            }
            urls.insert(track.id.0.clone(), url.clone());
        }
        track.into()
    }

    fn listed(&self, tracks: Vec<Track>) -> Vec<Found> {
        let tracks = tracks.into_iter().take(MAX_TRACKS);
        tracks.map(|track| self.found(track)).collect()
    }

    fn url(&self, id: &str) -> String {
        let known = self.0.lock().ok().and_then(|urls| urls.get(id).cloned());
        known.unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
    }
}

/// Mỗi điểm ba byte: lam, lục, đỏ, như tệp `.bgr` trong album của panel.
async fn picture(url: &str, path: &Path) -> std::io::Result<()> {
    let http = reqwest::Client::new();
    let fetch = music::fetch_square(&http, url, PICTURE_SIDE);
    let Ok(Some(pixels)) = tokio::time::timeout(PICTURE_TIMEOUT, fetch).await else {
        return Err(std::io::Error::other("không tải được ảnh"));
    };
    let bgr: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, _]| [b, g, r])
        .collect();
    let part = path.with_extension("part");
    std::fs::write(&part, bgr)?;
    std::fs::rename(&part, path)
}

async fn cover(http: reqwest::Client, url: String, id: String, dir: PathBuf) {
    let fetch = music::fetch_cover(&http, &url, COVER_SIDE);
    let Ok(Some(pixels)) = tokio::time::timeout(COVER_TIMEOUT, fetch).await else {
        eprintln!("bìa: không tải được cho {id}");
        return;
    };
    let (path, part) = (dir.join("cover.raw"), dir.join("cover.part"));
    let saved = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&part, pixels))
        .and_then(|()| std::fs::rename(&part, &path));
    match saved {
        Ok(()) => emit(&Event::Cover {
            id: &id,
            path: &path,
        }),
        Err(error) => eprintln!("bìa: không ghi được: {error}"),
    }
}

async fn explore(catalog: Arc<Catalog>, http: reqwest::Client, covers: Covers, dir: PathBuf) {
    let (dir, sleeves) = (dir.join("art"), |all: Vec<Sleeve>| {
        let shelved = |sleeve| Shelved::new(sleeve, Vec::new());
        all.into_iter().map(shelved).collect::<Vec<_>>()
    });
    let load = music::explore(&catalog, &http, &dir, ART_SIDE);
    let message = match tokio::time::timeout(EXPLORE_TIMEOUT, load).await {
        Ok(Ok(all)) => {
            emit(&Event::Explore {
                picks: Box::new(Shelved::new(all.picks, covers.listed(all.picks_tracks))),
                chart: Box::new(Shelved::new(all.chart, covers.listed(all.chart_tracks))),
                lists: sleeves(all.lists),
                artists: sleeves(all.artists),
            });
            return;
        }
        Ok(Err(error)) => error.to_string(),
        Err(_) => "timeout".into(),
    };
    emit(&Event::Error {
        message: format!("explore: {message}"),
    });
}

async fn open(catalog: Arc<Catalog>, covers: Covers, kind: Kind, id: String) {
    let target = match kind {
        Kind::Playlist => Target::Playlist(id.clone()),
        Kind::Album => Target::Album(id.clone()),
        Kind::Artist => Target::Artist(id.clone()),
    };
    let message = match tokio::time::timeout(OPEN_TIMEOUT, catalog.open(&target)).await {
        Ok(Ok(page)) => {
            emit(&Event::Page {
                id: &id,
                tracks: covers.listed(music::tracks(page)),
            });
            return;
        }
        Ok(Err(error)) => error.to_string(),
        Err(_) => "timeout".into(),
    };
    emit(&Event::Error {
        message: format!("open: {message}"),
    });
}

async fn lyrics(
    catalog: Arc<Catalog>,
    http: reqwest::Client,
    id: String,
    title: String,
    artists: String,
    seconds: u64,
) {
    let artist = artists.split(", ").next().unwrap_or("");
    let (track, duration) = (id.as_str().into(), Duration::from_secs(seconds));
    match music::lyrics(&catalog, &http, &track, &title, artist, duration).await {
        Ok(found) => {
            let found = found.unwrap_or_default();
            let line = |line: music::LyricLine| Line {
                at: line.at.as_millis() as u64,
                text: line.text,
            };
            emit(&Event::Lyrics {
                id: &id,
                timed: found.timed,
                lines: found.lines.into_iter().map(line).collect(),
            });
        }
        Err(error) => emit(&Event::Error {
            message: format!("lyrics: {error}"),
        }),
    }
}

async fn search(catalog: Arc<Catalog>, covers: Covers, query: String) {
    match catalog.search(&query, SearchKind::Songs).await {
        Ok(items) => emit(&Event::Results {
            query: &query,
            tracks: items
                .into_iter()
                .filter_map(|item| match item {
                    Item::Track(track) => Some(covers.found(track)),
                    _ => None,
                })
                .collect(),
        }),
        Err(error) => emit(&Event::Error {
            message: format!("search: {error}"),
        }),
    }
}

async fn radio(catalog: Arc<Catalog>, covers: Covers, id: String) {
    match catalog.radio(&id.as_str().into()).await {
        Ok(tracks) => emit(&Event::Radio {
            id: &id,
            tracks: tracks
                .into_iter()
                .map(|track| covers.found(track))
                .collect(),
        }),
        Err(error) => emit(&Event::Error {
            message: format!("radio: {error}"),
        }),
    }
}

fn write_pcm(mut pcm: music::PcmOut, mut out: File) {
    let mut samples = [0f32; 960]; // 20 ms
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    loop {
        let count = pcm.pull(&mut samples);
        if count == 0 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        bytes.clear();
        for sample in &samples[..count] {
            let sample = (sample * 32767.0) as i16; // `as` tự chặn ở biên
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        if out.write_all(&bytes).is_err() {
            exit(0); // bên đọc đã đóng
        }
    }
}

fn read_commands(tx: mpsc::UnboundedSender<Command>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str(&line) {
            Ok(command) => {
                if tx.send(command).is_err() {
                    break;
                }
            }
            Err(error) => emit(&Event::Error {
                message: format!("command: {error}"),
            }),
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if let [_, mode, url, path] = args.as_slice()
        && mode == "--picture"
    {
        return picture(url, Path::new(path)).await;
    }
    let cache_dir = std::env::args_os()
        .nth(1)
        .map_or_else(std::env::temp_dir, PathBuf::from);
    let out = File::from(std::io::stdout().as_fd().try_clone_to_owned()?);
    let http = reqwest::Client::new();
    let catalog = Arc::new(Catalog::new(http.clone(), cache_dir.clone()));
    let covers = Covers::default();
    let mut covering: Option<tokio::task::JoinHandle<()>> = None;
    let mut reading: Option<tokio::task::JoinHandle<()>> = None;
    let MusicIo {
        commands,
        mut events,
        clock,
        pcm,
    } = music::spawn(tokio::runtime::Handle::current(), Arc::clone(&catalog));
    std::thread::spawn(move || write_pcm(pcm, out));
    let (input_tx, mut input) = mpsc::unbounded_channel();
    std::thread::spawn(move || read_commands(input_tx));

    let mut current = Current::default();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            command = input.recv() => match command {
                None => exit(0),
                Some(Command::Search { query }) => {
                    tokio::spawn(search(Arc::clone(&catalog), covers.clone(), query));
                }
                Some(Command::Radio { id }) => {
                    tokio::spawn(radio(Arc::clone(&catalog), covers.clone(), id));
                }
                Some(Command::Explore) => {
                    tokio::spawn(explore(
                        Arc::clone(&catalog),
                        http.clone(),
                        covers.clone(),
                        cache_dir.clone(),
                    ));
                }
                Some(Command::Open { kind, id }) => {
                    tokio::spawn(open(Arc::clone(&catalog), covers.clone(), kind, id));
                }
                Some(Command::Lyrics { id, title, artist, seconds }) => {
                    if let Some(old) = reading.take() {
                        old.abort(); // chỉ bài đang phát mới cần lời
                    }
                    let (catalog, http) = (Arc::clone(&catalog), http.clone());
                    reading = Some(tokio::spawn(lyrics(
                        catalog, http, id, title, artist, seconds,
                    )));
                }
                Some(command) => {
                    if let Command::Play { id, .. } = &command {
                        if let Some(old) = covering.take() {
                            old.abort();
                        }
                        let url = covers.url(id);
                        covering = Some(tokio::spawn(cover(
                            http.clone(),
                            url,
                            id.clone(),
                            cache_dir.clone(),
                        )));
                    }
                    if let Some(command) = current.command(command) {
                        let _ = commands.send(command).await;
                    }
                }
            },
            Some(event) = events.recv() => {
                if let Some(event) = current.event(event) {
                    emit(&event);
                }
            }
            _ = tick.tick() => {
                if let Some(event) = current.position(&clock.borrow()) {
                    emit(&event);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(current: &mut Current, line: &str) -> Option<MusicCommand> {
        current.command(serde_json::from_str(line).unwrap())
    }

    #[test]
    fn events_name_the_current_track_and_drop_the_replaced_one() {
        let mut current = Current::default();
        play(&mut current, r#"{"cmd":"play","id":"a"}"#);
        assert_eq!(
            play(&mut current, r#"{"cmd":"play","id":"b","at":30}"#),
            Some(MusicCommand::Play {
                generation: 2,
                track: "b".into(),
                at: Duration::from_secs(30),
            })
        );
        assert!(current.event(MusicEvent::Ended { generation: 1 }).is_none());
        let started = current.event(MusicEvent::Started {
            generation: 2,
            duration: Duration::from_secs(200),
        });
        assert_eq!(
            serde_json::to_string(&started).unwrap(),
            r#"{"event":"started","id":"b","seconds":200}"#
        );
    }

    #[test]
    fn cover_url_comes_from_the_listing_or_the_video() {
        let covers = Covers::default();
        covers.found(Track {
            id: "a".into(),
            title: String::new(),
            artists: Vec::new(),
            album: None,
            duration: None,
            cover_url: Some("https://covers.test/a".into()),
        });
        assert_eq!(covers.url("a"), "https://covers.test/a");
        assert_eq!(covers.url("b"), "https://i.ytimg.com/vi/b/mqdefault.jpg");
    }

    #[test]
    fn position_is_reported_once_per_second_of_the_current_track() {
        let mut current = Current::default();
        play(&mut current, r#"{"cmd":"play","id":"a"}"#);
        let mut clock = PlaybackClock {
            generation: 1,
            position: Duration::from_millis(3100),
            at: std::time::Instant::now(),
            playing: false,
        };
        assert!(matches!(
            current.position(&clock),
            Some(Event::Position {
                id: "a",
                at: 3,
                ms: 3100,
            })
        ));
        clock.position = Duration::from_millis(3900);
        assert!(current.position(&clock).is_none());
        clock.position = Duration::from_millis(4000);
        clock.generation = 0;
        assert!(current.position(&clock).is_none());
    }
}
