//! Lời bài hát: ưu tiên bản có mốc thời gian của LRCLIB, không có thì lấy chữ thuần của YouTube Music.

use std::time::Duration;

use reqwest::{StatusCode, header::USER_AGENT};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{Catalog, CatalogError, TrackId};

const LRCLIB: &str = "https://lrclib.net";
const AGENT: &str = concat!("music-player/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(10);
/// Hai bản thu lệch hơn mức này thì mốc thời gian không khớp.
const SAME_SONG: f64 = 3.0;
/// Đoạn không hát ngắn hơn mức này thì không báo là dạo nhạc.
const MIN_SOLO: Duration = Duration::from_secs(4);
/// Câu dài hơn `LONG_LINE` là có dạo nhạc phía sau mà tệp lời không ghi; coi như hát xong sau `SUNG`.
const LONG_LINE: Duration = Duration::from_secs(12);
const SUNG: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lyrics {
    /// `false`: không có mốc, mọi `at` là 0.
    pub timed: bool,
    pub lines: Vec<LyricLine>,
}

/// `text` rỗng: đoạn dạo nhạc.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LyricLine {
    pub at: Duration,
    pub text: String,
}

/// `Ok(None)`: bài không có lời.
pub async fn lyrics(
    catalog: &Catalog,
    http: &reqwest::Client,
    id: &TrackId,
    title: &str,
    artist: &str,
    duration: Duration,
) -> Result<Option<Lyrics>, CatalogError> {
    find(catalog, http, LRCLIB, id, title, artist, duration).await
}

async fn find(
    catalog: &Catalog,
    http: &reqwest::Client,
    base: &str,
    id: &TrackId,
    title: &str,
    artist: &str,
    duration: Duration,
) -> Result<Option<Lyrics>, CatalogError> {
    let shared = lrclib(http, base, title, artist, duration).await;
    if let Ok(Some(record)) = &shared {
        if record.instrumental {
            return Ok(None);
        }
        let lines = timed_lines(record.synced_lyrics.as_deref().unwrap_or(""), duration);
        if !lines.is_empty() {
            return Ok(Some(Lyrics { timed: true, lines }));
        }
    }
    let own = catalog.lyrics_text(id).await;
    if let Ok(Some(text)) = &own
        && let Some(lyrics) = plain(text)
    {
        return Ok(Some(lyrics));
    }
    let shared = shared?;
    if let Some(lyrics) = shared.and_then(|record| plain(&record.plain_lyrics?)) {
        return Ok(Some(lyrics));
    }
    own.map(|_| None)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

impl Record {
    fn synced(&self) -> bool {
        let text = self.synced_lyrics.as_deref();
        text.is_some_and(|text| !text.trim().is_empty())
    }
}

async fn lrclib(
    http: &reqwest::Client,
    base: &str,
    title: &str,
    artist: &str,
    duration: Duration,
) -> Result<Option<Record>, CatalogError> {
    let artist = artist.trim();
    if artist.is_empty() || duration.is_zero() {
        return Ok(None); // LRCLIB từ chối, mà đoán theo tên bài thì dễ ra lời bài khác
    }
    let title = lookup_title(title, artist);
    let seconds = duration.as_secs().to_string();
    let names = [("track_name", title.as_str()), ("artist_name", artist)];
    let exact = [names[0], names[1], ("duration", seconds.as_str())];
    let exact: Option<Record> = get(http, format!("{base}/api/get"), &exact).await?;
    if exact
        .as_ref()
        .is_some_and(|record| record.instrumental || record.synced())
    {
        return Ok(exact);
    }
    let all: Option<Vec<Record>> = get(http, format!("{base}/api/search"), &names).await?;
    let mut close: Vec<Record> = all.unwrap_or_default();
    close.retain(|record| (record.duration - duration.as_secs_f64()).abs() <= SAME_SONG);
    let best = close.iter().position(Record::synced);
    Ok(match (best, exact) {
        (Some(best), _) => Some(close.swap_remove(best)),
        (None, Some(exact)) => Some(exact),
        (None, None) => close.into_iter().next(),
    })
}

/// `None`: máy chủ không có.
async fn get<T: DeserializeOwned>(
    http: &reqwest::Client,
    url: String,
    query: &[(&str, &str)],
) -> Result<Option<T>, CatalogError> {
    let request = http.get(url).header(USER_AGENT, AGENT).query(query);
    let response = request.timeout(TIMEOUT).send().await;
    let response = response.map_err(|_| CatalogError::Offline)?;
    match response.status() {
        StatusCode::NOT_FOUND => Ok(None),
        status if status.is_success() => response
            .json()
            .await
            .map(Some)
            .map_err(|error| CatalogError::Api(error.to_string())),
        status => Err(CatalogError::Api(format!("LRCLIB returned HTTP {status}"))),
    }
}

/// Tên trên YouTube hay kèm chữ không thuộc tên bài: "Ca sĩ - Bài (Official MV) ft. Ai đó | Kênh".
fn lookup_title(title: &str, artist: &str) -> String {
    let mut kept = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(end) = rest[open..].find(close).map(|end| open + end + 1) else {
            break;
        };
        kept.push_str(&rest[..open]);
        if !about_the_video(&rest[open + 1..end - 1]) {
            kept.push_str(&rest[open..end]);
        }
        rest = &rest[end..];
    }
    kept.push_str(rest);
    let mut name = kept.split(" | ").next().unwrap_or("").trim();
    if let Some((first, song)) = name.split_once(" - ")
        && !artist.is_empty()
        && first.trim().to_lowercase() == artist.to_lowercase()
    {
        name = song;
    }
    // Chỉ hạ chữ ASCII: vị trí byte phải giữ nguyên.
    let lower = name.to_ascii_lowercase();
    let guest = [" feat.", " ft.", " feat ", " ft "];
    if let Some(at) = guest.iter().filter_map(|mark| lower.find(mark)).min() {
        name = &name[..at];
    }
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn about_the_video(note: &str) -> bool {
    const WORDS: [&str; 12] = [
        "official",
        "video",
        "mv",
        "m/v",
        "audio",
        "lyric",
        "lyrics",
        "visualizer",
        "feat",
        "ft",
        "4k",
        "hd",
    ];
    let note = note.to_lowercase();
    note.split([' ', '.'])
        .any(|word| WORDS.contains(&word.trim()))
}

fn plain(text: &str) -> Option<Lyrics> {
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| LyricLine {
            at: Duration::ZERO,
            text: line.to_owned(),
        })
        .collect();
    (!lines.is_empty()).then_some(Lyrics {
        timed: false,
        lines,
    })
}

/// Đọc LRC. Rỗng nếu không có câu nào có mốc.
fn timed_lines(lrc: &str, duration: Duration) -> Vec<LyricLine> {
    let mut sung = Vec::new();
    for line in lrc.lines() {
        let (times, text) = split_times(line.trim());
        let text = without_word_times(text);
        for at in times {
            let text = text.clone();
            sung.push(LyricLine { at, text });
        }
    }
    if sung.iter().all(|line| line.text.is_empty()) {
        return Vec::new();
    }
    sung.sort_by_key(|line| line.at);

    let first = LyricLine {
        at: Duration::ZERO,
        text: String::new(),
    };
    let mut lines: Vec<LyricLine> = Vec::with_capacity(sung.len() + 2);
    let mut rest = std::iter::once(first).chain(sung).peekable();
    while let Some(line) = rest.next() {
        let end = rest.peek().map_or(duration, |next| next.at);
        let long = end.saturating_sub(line.at);
        if !line.text.is_empty() {
            let solo = line.at + SUNG;
            lines.push(line);
            if long > LONG_LINE {
                lines.push(LyricLine {
                    at: solo,
                    text: String::new(),
                });
            }
        } else if long >= MIN_SOLO && lines.last().is_none_or(|last| !last.text.is_empty()) {
            lines.push(line);
        }
    }
    lines
}

/// "[00:12.30][01:02.00]câu" → hai mốc và câu. Dòng thông tin như "[ar:…]" không có mốc nào.
fn split_times(mut line: &str) -> (Vec<Duration>, &str) {
    let mut times = Vec::new();
    while let Some((tag, rest)) = line.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        let Some(at) = parse_time(tag) else { break };
        times.push(at);
        line = rest.trim_start();
    }
    (times, line)
}

/// Bỏ mốc của từng từ "<00:12.30>" và dấu nốt nhạc.
fn without_word_times(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let end = rest[open..].find('>').map(|end| open + end);
        let Some(end) = end.filter(|end| parse_time(&rest[open + 1..*end]).is_some()) else {
            kept.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        kept.push_str(&rest[..open]);
        rest = &rest[end + 1..];
    }
    kept.push_str(rest);
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .trim_matches(|mark| matches!(mark, '♪' | '♫' | ' '))
        .to_owned()
}

/// "phút:giây" hoặc "phút:giây.phần"
fn parse_time(tag: &str) -> Option<Duration> {
    let (minutes, seconds) = tag.trim().split_once(':')?;
    let digits = |text: &str| text.starts_with(|first: char| first.is_ascii_digit());
    if !digits(minutes) || !digits(seconds) {
        return None;
    }
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok().filter(|seconds| *seconds < 60.0)?;
    let millis = (seconds * 1000.0).round() as u64;
    Some(Duration::from_millis(u64::from(minutes) * 60_000 + millis))
}

#[cfg(test)]
mod tests;
