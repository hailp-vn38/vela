use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;

use super::support::{LocalServer, Response, homepage, homepage_with_visitor};
use crate::innertube::api::Api;

#[tokio::test]
async fn valid_credentials_are_reused_from_disk_cache() {
    let cache_dir = tempfile::tempdir().unwrap();
    let first_server = LocalServer::start(vec![homepage(), Response::json(200, "{}")]).await;
    let first_api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        first_server.base_url.clone(),
    );
    first_api
        .post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();
    first_server.finish().await;

    let second_server = LocalServer::start(vec![Response::json(200, "{}")]).await;
    let second_api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        second_server.base_url.clone(),
    );
    second_api
        .post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();

    let requests = second_server.finish().await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("POST /youtubei/v1/browse?prettyPrint=false "));
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("x-goog-visitor-id: visitor-1")
    );
}

#[tokio::test]
async fn credentials_older_than_24_hours_are_refreshed() {
    let cache_dir = tempfile::tempdir().unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        cache_dir.path().join("innertube.json"),
        serde_json::to_vec(&json!({
            "client_version":"1.old",
            "visitor_data":"visitor-old",
            "yec_cookie":null,
            "fetched_at_unix_secs":now - 24 * 60 * 60 - 1
        }))
        .unwrap(),
    )
    .unwrap();
    let server = LocalServer::start(vec![
        homepage_with_visitor("visitor-new"),
        Response::json(200, "{}"),
    ])
    .await;
    let api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    api.post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();

    let requests = server.finish().await;
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-goog-visitor-id: visitor-new")
    );
}
