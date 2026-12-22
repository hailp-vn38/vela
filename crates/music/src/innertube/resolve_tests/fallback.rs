use super::super::{Codec, Media, Mode, Resolver};
use super::support::LocalServer;
use super::{fixture, homepage, request_body, resolver};

#[tokio::test]
async fn unavailable_visionos_response_retries_with_ios_producer_and_aac() {
    let server = LocalServer::start(vec![
        homepage("visitor-1"),
        fixture("unavailable.json"),
        fixture("ios_aac.json"),
    ])
    .await;
    let resolver = resolver(&server);

    let resolved = resolver.resolve("dQw4w9WgXcQ", Mode::File).await.unwrap();
    let requests = server.finish().await;

    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-youtube-client-name: 101")
    );
    assert!(
        requests[2]
            .to_ascii_lowercase()
            .contains("x-youtube-client-name: 92")
    );
    assert_eq!(
        request_body(&requests[2])["context"]["client"]["clientName"],
        "IOS_PRODUCER"
    );
    assert_eq!(resolved.codec, Codec::Aac);
    assert!(matches!(resolved.media, Media::File { ref url, .. } if url.ends_with("itag=140")));
    assert!(resolved.user_agent.contains("youtubeproducer"));
}

#[tokio::test]
async fn other_playability_errors_refresh_visitor_and_retry_once() {
    let server = LocalServer::start(vec![
        homepage("visitor-1"),
        fixture("generic_error.json"),
        homepage("visitor-2"),
        fixture("visionos.json"),
    ])
    .await;
    let resolver = resolver(&server);

    resolver.resolve("dQw4w9WgXcQ", Mode::File).await.unwrap();
    let requests = server.finish().await;

    assert_eq!(requests.len(), 4);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-youtube-client-name: 101")
    );
    assert_eq!(
        request_body(&requests[3])["context"]["client"]["visitorData"],
        "visitor-2"
    );
}

#[tokio::test]
async fn forbidden_player_request_is_tried_again_with_the_same_visitor() {
    let mut forbidden = fixture("visionos.json");
    forbidden.status = 403;
    let server = LocalServer::start(vec![
        homepage("visitor-1"),
        forbidden,
        fixture("visionos.json"),
    ])
    .await;
    let resolver = resolver(&server);

    resolver.resolve("dQw4w9WgXcQ", Mode::File).await.unwrap();
    let requests = server.finish().await;

    assert_eq!(requests.len(), 3);
    assert_eq!(
        request_body(&requests[2])["context"]["client"]["visitorData"],
        "visitor-1"
    );
}
