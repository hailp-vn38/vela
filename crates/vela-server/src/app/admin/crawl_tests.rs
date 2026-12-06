use super::*;

use crate::{
    app::{AppState, router_with_state},
    config::AppConfig,
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
};
use axum::{Router, extract::State, http::HeaderMap, routing::get};
use reqwest::StatusCode;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

async fn unauthorized(State(seen): State<Arc<AtomicUsize>>, headers: HeaderMap) -> Response {
    if headers
        .get("x-api-key")
        .is_some_and(|value| value == "crawl-secret-token")
    {
        seen.fetch_add(1, Ordering::SeqCst);
    }
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    (StatusCode::UNAUTHORIZED, "upstream rejected authentication").into_response()
}

struct Harness {
    root: String,
    token: String,
    temp: std::path::PathBuf,
    server: tokio::task::JoinHandle<()>,
    crawl_server: tokio::task::JoinHandle<()>,
    seen_credentials: Arc<AtomicUsize>,
    crawl_addr: std::net::SocketAddr,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
        self.crawl_server.abort();
        let _ = std::fs::remove_dir_all(&self.temp);
    }
}

async fn spawn() -> Harness {
    let temp = std::env::temp_dir().join(format!("crawl-admin-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp).unwrap();
    let crawl_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let crawl_addr = crawl_listener.local_addr().unwrap();
    let seen_credentials = Arc::new(AtomicUsize::new(0));
    let crawl_router = Router::new()
        .route("/page", get(unauthorized))
        .with_state(Arc::clone(&seen_credentials));
    let crawl_server = tokio::spawn(async move {
        axum::serve(crawl_listener, crawl_router).await.unwrap();
    });

    let mut config: AppConfig = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[api]
enabled = true
jwt_secret = "crawl-admin-test-jwt-signing-secret-0123456789"
"#,
    )
    .unwrap();
    config.database.url = format!("sqlite://{}?mode=rwc", temp.join("server.db").display());
    let database = Database::connect(&config.database).await.unwrap();
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[19u8; 32]).unwrap());
    let lifecycle = RuntimeLifecycle::from_config(&config);
    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        resolver,
        lifecycle,
    );
    Arc::make_mut(&mut state.config).wiki.vault_dir = temp.join("wiki");
    state.flow_wiki_engine = Some(Arc::new(
        llm_wiki::WikiEngine::open(temp.join("wiki")).unwrap(),
    ));
    crate::app::admin_web_token::seed_default_admin_password(
        state.database.as_ref().unwrap().pool(),
    )
    .await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, router_with_state(state))
            .await
            .unwrap();
    });
    let root = format!("http://{addr}");
    let client = reqwest::Client::new();
    let token = crate::app::admin_web_token::admin_web_token(&client, &root).await;
    Harness {
        root,
        token,
        temp,
        server,
        crawl_server,
        seen_credentials,
        crawl_addr,
    }
}

fn flow_toml(crawl_addr: std::net::SocketAddr, title: &str) -> String {
    format!(
        r#"
id = "secret-crawl"
title = "{title}"
allowed_hosts = ["127.0.0.1"]

[auth]
kind = "header"
header = "x-api-key"

[crawl]
seeds = ["http://{crawl_addr}/page"]
scope = {{ same_host = true }}
max_pages = 1
max_depth = 0
min_host_delay_ms = 1000
obey_robots = false
content_selector = "main"
"#
    )
}

fn cookie_flow_toml(crawl_addr: std::net::SocketAddr) -> String {
    format!(
        r#"
id = "cookie-crawl"
title = "Cookie flow"
allowed_hosts = ["127.0.0.1"]

[auth]
kind = "captured_cookies"
login_url = "http://{crawl_addr}/login"

[crawl]
seeds = ["http://{crawl_addr}/page"]
scope = {{ same_host = true }}
max_pages = 1
max_depth = 0
min_host_delay_ms = 1000
obey_robots = false
"#
    )
}

#[tokio::test]
async fn admin_flow_crud_toml_runs_and_credentials_are_write_only() {
    let harness = spawn().await;
    let client = reqwest::Client::new();
    let flow_text = flow_toml(harness.crawl_addr, "Local private flow");

    let invalid = client
        .post(format!("{}/api/admin/crawl/flows", harness.root))
        .bearer_auth(&harness.token)
        .header("content-type", "application/toml")
        .body(flow_text.replace("secret-crawl", "Bad ID"))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let invalid_body: serde_json::Value = invalid.json().await.unwrap();
    assert_eq!(invalid_body["field"], "id");

    let created = client
        .post(format!("{}/api/admin/crawl/flows", harness.root))
        .bearer_auth(&harness.token)
        .header("content-type", "application/toml")
        .body(flow_text.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);

    let updated = client
        .put(format!(
            "{}/api/admin/crawl/flows/secret-crawl",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .header("content-type", "application/toml")
        .body(flow_toml(harness.crawl_addr, "Updated local flow"))
        .send()
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);

    let secret = "crawl-secret-token";
    let credential = client
        .put(format!(
            "{}/api/admin/crawl/flows/secret-crawl/credential",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .json(&serde_json::json!({"credential":secret}))
        .send()
        .await
        .unwrap();
    assert_eq!(credential.status(), StatusCode::OK);
    let credential_body = credential.text().await.unwrap();
    assert!(!credential_body.contains(secret));
    assert!(credential_body.contains("masked_key"));

    let enabled = client
        .put(format!(
            "{}/api/admin/crawl/flows/secret-crawl/enabled",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .json(&serde_json::json!({"enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);

    let get = client
        .get(format!(
            "{}/api/admin/crawl/flows/secret-crawl",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(get.status(), StatusCode::OK);
    let get_body = get.text().await.unwrap();
    assert!(!get_body.contains(secret));
    assert!(get_body.contains("Updated local flow"));
    assert!(get_body.contains("\"status\":\"ready\""));

    let list = client
        .get(format!("{}/api/admin/crawl/flows", harness.root))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let list_body = list.text().await.unwrap();
    assert!(!list_body.contains(secret));

    let run = client
        .post(format!(
            "{}/api/admin/crawl/flows/secret-crawl/run",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(run.status(), StatusCode::ACCEPTED);
    let run_body: serde_json::Value = run.json().await.unwrap();
    assert_eq!(run_body["status"], "queued");
    assert!(!run_body.to_string().contains(secret));

    let duplicate = client
        .post(format!(
            "{}/api/admin/crawl/flows/secret-crawl/run",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    assert!(!duplicate.text().await.unwrap().contains(secret));

    let runs_url = format!("{}/api/admin/crawl/flows/secret-crawl/runs", harness.root);
    let runs_body = tokio::time::timeout(std::time::Duration::from_secs(4), async {
        loop {
            let response = client
                .get(&runs_url)
                .bearer_auth(&harness.token)
                .send()
                .await
                .unwrap();
            let body = response.text().await.unwrap();
            if body.contains("needs_login") {
                break body;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("manual run reaches a terminal auth status");
    assert!(!runs_body.contains(secret));
    assert!(runs_body.contains("\"error\":null"));
    assert_eq!(harness.seen_credentials.load(Ordering::SeqCst), 1);

    let deleted = client
        .delete(format!(
            "{}/api/admin/crawl/flows/secret-crawl",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn cookie_import_is_write_only_and_updates_flow_status() {
    let harness = spawn().await;
    let client = reqwest::Client::new();
    let created = client
        .post(format!("{}/api/admin/crawl/flows", harness.root))
        .bearer_auth(&harness.token)
        .header("content-type", "application/toml")
        .body(cookie_flow_toml(harness.crawl_addr))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);

    let enabled = client
        .put(format!(
            "{}/api/admin/crawl/flows/cookie-crawl/enabled",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .json(&serde_json::json!({"enabled":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::OK);

    let cookie = "private-session-cookie";
    let json_import = client
        .post(format!(
            "{}/api/admin/crawl/flows/cookie-crawl/cookies",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .header("content-type", "application/json")
        .body(format!(
            r#"{{"cookies":[{{"name":"session","value":"{cookie}","domain":"127.0.0.1","path":"/"}}]}}"#
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(json_import.status(), StatusCode::OK);
    let json_body = json_import.text().await.unwrap();
    assert!(!json_body.contains(cookie));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&json_body).unwrap()["status"],
        "ready"
    );

    let netscape_cookie = "netscape-session-cookie";
    let netscape_import = client
        .post(format!(
            "{}/api/admin/crawl/flows/cookie-crawl/cookies",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .header("content-type", "text/plain")
        .body(format!(
            "# Netscape HTTP Cookie File\n127.0.0.1\tFALSE\t/\tFALSE\t0\tsession\t{netscape_cookie}\n"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(netscape_import.status(), StatusCode::OK);
    assert!(
        !netscape_import
            .text()
            .await
            .unwrap()
            .contains(netscape_cookie)
    );

    let get = client
        .get(format!(
            "{}/api/admin/crawl/flows/cookie-crawl",
            harness.root
        ))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(get.status(), StatusCode::OK);
    let get_body = get.text().await.unwrap();
    assert!(get_body.contains("\"status\":\"ready\""));
    assert!(!get_body.contains(cookie));
    assert!(!get_body.contains(netscape_cookie));

    let list = client
        .get(format!("{}/api/admin/crawl/flows", harness.root))
        .bearer_auth(&harness.token)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let list_body = list.text().await.unwrap();
    assert!(!list_body.contains(cookie));
    assert!(!list_body.contains(netscape_cookie));

    let pool = sqlx::SqlitePool::connect(&format!(
        "sqlite://{}",
        harness.temp.join("server.db").display()
    ))
    .await
    .unwrap();
    let sealed: String =
        sqlx::query_scalar("SELECT sealed_jar FROM crawl_sessions WHERE flow_id = 'cookie-crawl'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!sealed.contains(cookie));
    assert!(!sealed.contains(netscape_cookie));
    pool.close().await;
}
