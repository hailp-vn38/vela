use std::time::Duration;

use super::super::{Codec, Media, Mode, ResolveError};
use super::{request_body, resolve_fixture, resolve_fixture_error};

#[tokio::test]
async fn file_mode_prefers_opus_itag_251_and_reads_format_loudness() {
    let (resolved, requests) = resolve_fixture("visionos.json", Mode::File).await;

    assert!(
        matches!(resolved.media, Media::File { ref url, size: Some(314_572) }
        if url == "https://rr1---sn.googlevideo.com/videoplayback?itag=251")
    );
    assert_eq!(resolved.duration, Some(Duration::from_millis(212_000)));
    assert_eq!(resolved.loudness_db, Some(-6.25));
    assert_eq!(resolved.codec, Codec::Opus);
    assert!(resolved.user_agent.contains("Macintosh"));
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-youtube-client-name: 101")
    );
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-youtube-client-version: 1.02")
    );
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("origin: https://www.youtube.com")
    );
    let body = request_body(&requests[1]);
    assert_eq!(body["videoId"], "dQw4w9WgXcQ");
    assert_eq!(body["context"]["client"]["clientName"], "VISIONOS");
    assert_eq!(body["context"]["client"]["visitorData"], "visitor-1");
}

#[tokio::test]
async fn file_mode_uses_aac_140_when_opus_is_missing_and_rejects_139() {
    let (resolved, _) = resolve_fixture("aac_only.json", Mode::File).await;
    assert!(matches!(resolved.media, Media::File { ref url, .. }
        if url == "https://rr1---sn.googlevideo.com/videoplayback?itag=140"));
    assert_eq!(resolved.codec, Codec::Aac);
    assert_eq!(resolved.loudness_db, Some(-2.5));

    let error = resolve_fixture_error("only_139.json", Mode::File).await;
    assert!(matches!(error, ResolveError::NotPlayable));
}

#[tokio::test]
async fn login_required_is_a_needs_account_failure_without_retry() {
    let error = resolve_fixture_error("login_required.json", Mode::File).await;
    assert!(matches!(error, ResolveError::NeedsAccount));
}
