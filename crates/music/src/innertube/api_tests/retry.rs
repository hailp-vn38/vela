use serde_json::json;

use super::support::{LocalServer, Response, homepage, homepage_with_visitor};
use crate::innertube::api::Api;

#[tokio::test]
async fn anonymous_home_and_api_requests_use_browser_user_agent() {
    let server = LocalServer::start(vec![homepage(), Response::json(200, "{}")]).await;
    let cache_dir = tempfile::tempdir().unwrap();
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
    let home_headers = requests[0].to_ascii_lowercase();
    let api_headers = requests[1].to_ascii_lowercase();
    let home_user_agent = home_headers
        .lines()
        .find(|line| line.starts_with("user-agent: "))
        .expect("homepage request did not include User-Agent");
    let api_user_agent = api_headers
        .lines()
        .find(|line| line.starts_with("user-agent: "))
        .expect("InnerTube request did not include User-Agent");
    assert!(home_user_agent.starts_with("user-agent: mozilla/5.0"));
    assert_eq!(home_user_agent, api_user_agent);
}

#[tokio::test]
async fn retries_forbidden_response_and_sends_web_remix_context() {
    let mut home = homepage();
    home.headers
        .push(("Set-Cookie", "__Secure-YEC=yec-token; Path=/; Secure"));
    let server = LocalServer::start(vec![
        home,
        Response::json(403, "{}"),
        Response::json(403, "{}"),
        Response::json(200, r#"{"ok":true}"#),
    ])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    let result = api
        .post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();
    assert_eq!(result, json!({"ok":true}));

    let requests = server.finish().await;
    assert_eq!(requests.len(), 4);
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("cookie: socs=caisaiad")
    );
    assert!(requests[1].starts_with("POST /youtubei/v1/browse?prettyPrint=false "));
    for header in [
        "x-youtube-client-name: 67",
        "x-youtube-client-version: 1.2026.test",
        "x-goog-visitor-id: visitor-1",
        "origin: https://music.youtube.com",
        "referer: https://music.youtube.com/",
        "cookie: socs=caisaiad; __secure-yec=yec-token",
    ] {
        assert!(
            requests[1].to_ascii_lowercase().contains(header),
            "{header}"
        );
    }
    let body = requests[1].split_once("\r\n\r\n").unwrap().1;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        json!({
            "browseId":"FEwhat_to_watch",
            "context":{"client":{
                "clientName":"WEB_REMIX",
                "clientVersion":"1.2026.test",
                "visitorData":"visitor-1",
                "hl":"vi",
                "gl":"VN",
                "timeZone":"Asia/Ho_Chi_Minh",
                "utcOffsetMinutes":420
            }}
        })
    );
}

#[tokio::test]
async fn uses_fallback_client_version_when_home_page_omits_it() {
    let server = LocalServer::start(vec![
        Response {
            status: 200,
            body: r#"{"INNERTUBE_CONTEXT_GL":"VN","VISITOR_DATA":"visitor-1"}"#.into(),
            headers: vec![("Content-Type", "text/html")],
        },
        Response::json(200, "{}"),
    ])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    api.post("browse", json!({"browseId":"FEwhat_to_watch"}), None)
        .await
        .unwrap();

    let requests = server.finish().await;
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-youtube-client-version: 1.20261006.10.00")
    );
}

#[tokio::test]
async fn refreshes_visitor_data_after_bad_request_before_retrying() {
    let server = LocalServer::start(vec![
        homepage(),
        Response::json(400, "{}"),
        homepage_with_visitor("visitor-2"),
        Response::json(200, r#"{"ok":true}"#),
    ])
    .await;
    let cache_dir = tempfile::tempdir().unwrap();
    let api = Api::with_base_url(
        reqwest::Client::new(),
        cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    );

    assert_eq!(
        api.post("browse", json!({"browseId":"FEwhat_to_watch"}), Some("en"))
            .await
            .unwrap(),
        json!({"ok":true})
    );
    let requests = server.finish().await;
    assert_eq!(requests.len(), 4);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("x-goog-visitor-id: visitor-1")
    );
    assert!(
        requests[3]
            .to_ascii_lowercase()
            .contains("x-goog-visitor-id: visitor-2")
    );
    let body = requests[3].split_once("\r\n\r\n").unwrap().1;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap()["context"]["client"]["hl"],
        "en"
    );
}
