use std::sync::Arc;

use serde_json::Value;

use super::{Mode, ResolveError, Resolver, YouTube};
use crate::innertube::api::Api;

mod fallback;
mod files;
mod hls;
mod live;
mod support;

use support::{LocalResponse, LocalServer};

fn resolver(server: &LocalServer) -> YouTube {
    let api = Arc::new(Api::with_base_url(
        reqwest::Client::new(),
        server.cache_dir.path().to_path_buf(),
        server.base_url.clone(),
    ));
    YouTube::with_player_url(
        api,
        format!("{}/youtubei/v1/player?prettyPrint=false", server.base_url),
    )
}

fn fixture(name: &str) -> LocalResponse {
    LocalResponse {
        status: 200,
        body: fixture_text(name),
        content_type: "application/json",
    }
}

fn fixture_text(name: &str) -> String {
    let path = format!("../../../tests/fixtures/resolve/{name}");
    match name {
        "visionos.json" => include_str!("../../../tests/fixtures/resolve/visionos.json").to_owned(),
        "aac_only.json" => include_str!("../../../tests/fixtures/resolve/aac_only.json").to_owned(),
        "only_139.json" => include_str!("../../../tests/fixtures/resolve/only_139.json").to_owned(),
        "login_required.json" => {
            include_str!("../../../tests/fixtures/resolve/login_required.json").to_owned()
        }
        "unavailable.json" => {
            include_str!("../../../tests/fixtures/resolve/unavailable.json").to_owned()
        }
        "ios_aac.json" => include_str!("../../../tests/fixtures/resolve/ios_aac.json").to_owned(),
        "generic_error.json" => {
            include_str!("../../../tests/fixtures/resolve/generic_error.json").to_owned()
        }
        "hls.json" => include_str!("../../../tests/fixtures/resolve/hls.json").to_owned(),
        "hls_no_duration.json" => {
            include_str!("../../../tests/fixtures/resolve/hls_no_duration.json").to_owned()
        }
        _ => panic!("unknown fixture {path}"),
    }
}

fn request_body(request: &str) -> Value {
    let (_, body) = request.split_once("\r\n\r\n").unwrap();
    serde_json::from_str(body).unwrap()
}

fn homepage(visitor_data: &str) -> LocalResponse {
    LocalResponse {
        status: 200,
        body: format!(
            r#"{{"INNERTUBE_CONTEXT_GL":"VN","VISITOR_DATA":"{visitor_data}","INNERTUBE_CLIENT_VERSION":"1.2026.test"}}"#
        ),
        content_type: "text/html",
    }
}

async fn resolve_fixture(name: &str, mode: Mode) -> (super::Resolved, Vec<String>) {
    let server = LocalServer::start(vec![homepage("visitor-1"), fixture(name)]).await;
    let resolver = resolver(&server);
    let resolved = resolver.resolve("dQw4w9WgXcQ", mode).await.unwrap();
    (resolved, server.finish().await)
}

async fn resolve_fixture_error(name: &str, mode: Mode) -> ResolveError {
    let server = LocalServer::start(vec![homepage("visitor-1"), fixture(name)]).await;
    let resolver = resolver(&server);
    let error = resolver.resolve("dQw4w9WgXcQ", mode).await.unwrap_err();
    server.finish().await;
    error
}
