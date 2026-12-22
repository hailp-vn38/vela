use std::time::Duration;

use super::super::{Media, Mode, Resolver};
use super::support::{LocalResponse, LocalServer};
use super::{fixture, homepage, resolver};

#[tokio::test]
async fn hls_mode_selects_group_234_audio_and_accumulates_segment_starts() {
    let server = LocalServer::start(vec![
        homepage("visitor-1"),
        fixture("hls.json"),
        master_playlist(),
        media_playlist(),
    ])
    .await;
    let resolver = resolver(&server);

    let resolved = resolver.resolve("dQw4w9WgXcQ", Mode::Hls).await.unwrap();
    let requests = server.finish().await;
    let Media::Segments { starts, urls } = resolved.media else {
        panic!("HLS mode must return segments");
    };
    assert_eq!(starts, [Duration::ZERO, Duration::from_millis(1_500)]);
    assert_eq!(urls.len(), 2);
    assert!(urls[0].ends_with("segment-1.aac"));
    assert!(urls[1].ends_with("segment-2.aac"));
    assert_eq!(resolved.duration, Some(Duration::from_millis(4_000)));
    assert_eq!(resolved.loudness_db, Some(-3.0));
    assert_eq!(requests.len(), 4);
    assert!(requests[2].starts_with("GET /master.m3u8 "));
    assert!(requests[3].starts_with("GET /audio.m3u8 "));
    assert!(
        requests[2]
            .to_ascii_lowercase()
            .contains("user-agent: mozilla/5.0")
    );
}

#[tokio::test]
async fn hls_duration_falls_back_to_total_segment_duration() {
    let server = LocalServer::start(vec![
        homepage("visitor-1"),
        fixture("hls_no_duration.json"),
        master_playlist(),
        media_playlist(),
    ])
    .await;
    let resolver = resolver(&server);

    let resolved = resolver.resolve("dQw4w9WgXcQ", Mode::Hls).await.unwrap();
    server.finish().await;

    assert_eq!(resolved.duration, Some(Duration::from_millis(3_250)));
}

fn master_playlist() -> LocalResponse {
    LocalResponse {
        status: 200,
        body: include_str!("../../../tests/fixtures/resolve/master.m3u8").to_owned(),
        content_type: "application/vnd.apple.mpegurl",
    }
}

fn media_playlist() -> LocalResponse {
    LocalResponse {
        status: 200,
        body: include_str!("../../../tests/fixtures/resolve/audio.m3u8").to_owned(),
        content_type: "application/vnd.apple.mpegurl",
    }
}
