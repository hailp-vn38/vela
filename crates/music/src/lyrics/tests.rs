use super::*;

#[allow(dead_code, clippy::duplicate_mod)]
#[path = "../innertube/api_tests/support.rs"]
mod support;

use support::{LocalServer, Response};

const SONG: Duration = Duration::from_secs(180);

fn shown(lrc: &str, seconds: u64) -> Vec<(u64, String)> {
    timed_lines(lrc, Duration::from_secs(seconds))
        .into_iter()
        .map(|line| (line.at.as_millis() as u64, line.text))
        .collect()
}

fn own(all: &[(u64, &str)]) -> Vec<(u64, String)> {
    all.iter().map(|(at, text)| (*at, (*text).into())).collect()
}

#[test]
fn reads_times_repeats_and_word_marks() {
    let lrc =
        "[ar:Ai]\n[00:01.25]câu <một\n[00:06.5][00:03]<00:03.00>hai <00:04.00>từ\nkhông mốc\n";
    assert_eq!(
        shown(lrc, 10),
        own(&[(1250, "câu <một"), (3000, "hai từ"), (6500, "hai từ")])
    );
    assert!(shown("chỉ có chữ\n[00:99.00]giây sai", 10).is_empty());
    assert!(shown("[00:01.00]\n[00:09.00]♪", 60).is_empty());
}

#[test]
fn marks_solos_but_not_short_breaks() {
    let lrc = "[00:14.00]mở đầu\n[00:20.00]\n[00:22.00]nghỉ ngắn\n[00:28.00]♪\n[00:40.00]câu dài\n[01:00.00]cuối";
    assert_eq!(
        shown(lrc, 65),
        own(&[
            (0, ""),
            (14_000, "mở đầu"),
            (22_000, "nghỉ ngắn"),
            (28_000, ""),
            (40_000, "câu dài"),
            (46_000, ""),
            (60_000, "cuối"),
        ])
    );
}

#[test]
fn cleans_the_title() {
    for (title, artist, name) in [
        ("Ai - Bài (Official Video) (feat. Khách)", "ai", "Bài"),
        ("Bài hát [MV 4K] ft. Khách", "Ai", "Bài hát"),
        ("ĐA TẠ | (MV 4K) Ca Nhạc", "Ai", "ĐA TẠ"),
        ("xương rồng (intro)", "Ai", "xương rồng (intro)"),
        ("Người khác - Bài", "Ai", "Người khác - Bài"),
        ("Hở ngoặc (Ấ", "", "Hở ngoặc (Ấ"),
    ] {
        assert_eq!(lookup_title(title, artist), name);
    }
}

fn record(seconds: u64, synced: Option<&str>, plain: Option<&str>) -> serde_json::Value {
    serde_json::json!({ "duration": seconds, "syncedLyrics": synced, "plainLyrics": plain })
}

/// Trả lời lần lượt; máy chủ này đóng cả vai LRCLIB lẫn YouTube Music.
async fn ask(answers: Vec<(u16, String)>) -> (Result<Option<Lyrics>, CatalogError>, Vec<String>) {
    ask_by("Ai", answers).await
}

async fn ask_by(
    artist: &str,
    answers: Vec<(u16, String)>,
) -> (Result<Option<Lyrics>, CatalogError>, Vec<String>) {
    let answers = answers
        .iter()
        .map(|(code, body)| Response::json(*code, body));
    let server = LocalServer::start(answers.collect()).await;
    let http = reqwest::Client::new();
    let cache = tempfile::tempdir().unwrap();
    let catalog =
        Catalog::with_base_url(http.clone(), cache.path().into(), server.base_url.clone());
    let id = "a".into();
    let found = find(&catalog, &http, &server.base_url, &id, "Bai", artist, SONG).await;
    let requests = server.requests.lock().unwrap().clone();
    (found, requests)
}

const HOME: &str = r#"{"INNERTUBE_CONTEXT_GL":"VN","VISITOR_DATA":"v"}"#;

#[tokio::test]
async fn exact_match_with_times_needs_one_request() {
    let hit = record(180, Some("[00:01.00]co moc"), Some("thuong"));
    let (found, requests) = ask(vec![(200, hit.to_string())]).await;
    let found = found.unwrap().unwrap();
    assert!(found.timed);
    assert_eq!(found.lines[0].text, "co moc");
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /api/get?track_name=Bai&artist_name=Ai&duration=180 "));
    assert!(
        requests[0]
            .to_lowercase()
            .contains("user-agent: music-player/")
    );
}

#[tokio::test]
async fn search_takes_only_the_same_length() {
    let all = serde_json::json!([
        record(200, Some("[00:01.00]ban khac"), None),
        record(181, None, Some("thuong")),
        record(178, Some("[00:01.00]dung ban"), None),
    ]);
    let (found, _) = ask(vec![(404, "{}".into()), (200, all.to_string())]).await;
    assert_eq!(found.unwrap().unwrap().lines[0].text, "dung ban");
}

#[tokio::test]
async fn lrclib_is_not_asked_without_an_artist() {
    let (found, requests) = ask_by("", vec![(200, HOME.into()), (200, "{}".into())]).await;
    assert!(matches!(found, Ok(None)));
    assert!(!requests.iter().any(|request| request.contains("/api/")));
}

#[tokio::test]
async fn instrumental_has_no_lyrics() {
    let hit = r#"{"duration":180,"instrumental":true,"syncedLyrics":null,"plainLyrics":null}"#;
    let (found, requests) = ask(vec![(200, hit.into())]).await;
    assert!(matches!(found, Ok(None)));
    assert_eq!(requests.len(), 1);
}

#[tokio::test]
async fn plain_text_comes_from_youtube_before_lrclib() {
    let shared = record(180, None, Some("cua lrclib")).to_string();
    let next = include_str!("../../tests/fixtures/radio.json").to_owned();
    let text = include_str!("../../tests/fixtures/lyrics.json").to_owned();
    let start = vec![(200, shared), (200, "[]".into()), (200, HOME.into())];
    let mut both = start.clone();
    both.extend([(200, next), (200, text)]);
    let (found, _) = ask(both).await;
    let found = found.unwrap().unwrap();
    assert!(!found.timed && found.lines[0].text != "cua lrclib");

    let mut only_shared = start;
    only_shared.push((200, "{}".into()));
    let (found, _) = ask(only_shared).await;
    assert_eq!(found.unwrap().unwrap().lines[0].text, "cua lrclib");
}

#[tokio::test]
async fn a_failing_server_is_an_error_not_a_song_without_lyrics() {
    let answers = vec![(500, "{}".into()), (200, HOME.into()), (200, "{}".into())];
    assert!(ask(answers).await.0.is_err());
    let answers = vec![
        (404, "{}".into()),
        (200, "[]".into()),
        (200, HOME.into()),
        (200, "{}".into()),
    ];
    assert!(matches!(ask(answers).await.0, Ok(None)));
}
