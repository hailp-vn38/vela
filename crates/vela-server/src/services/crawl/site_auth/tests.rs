use super::*;

use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher},
};
use axum::extract::State;

#[derive(Clone)]
struct VerifyState;

async fn verification_page(
    State(_state): State<VerifyState>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    match headers
        .get(axum::http::header::COOKIE)
        .and_then(|value| value.to_str().ok())
    {
        Some("session=live") => {
            axum::response::Html("<div class='user-menu'>ok</div>").into_response()
        }
        Some("session=missing-selector") => {
            axum::response::Html("<main>logged out</main>").into_response()
        }
        _ => axum::response::Redirect::temporary("/login").into_response(),
    }
}

async fn login_page() -> axum::response::Html<&'static str> {
    axum::response::Html("<form>login</form>")
}

#[derive(Default)]
struct CrawlState {
    changed_calls: std::sync::atomic::AtomicUsize,
    expired_calls: std::sync::atomic::AtomicUsize,
}

async fn changed_page(
    State(state): State<Arc<CrawlState>>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    state
        .changed_calls
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if headers
        .get(axum::http::header::COOKIE)
        .and_then(|value| value.to_str().ok())
        != Some("session=live")
    {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    axum::response::Html(
        "<html><body><article><h1>Updated private article</h1><p>New content</p></article></body></html>",
    )
    .into_response()
}

async fn expired_page(State(state): State<Arc<CrawlState>>) -> axum::response::Response {
    use axum::response::IntoResponse;
    let calls = state
        .expired_calls
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if calls == 0 {
        axum::http::StatusCode::UNAUTHORIZED.into_response()
    } else {
        axum::response::Html("<main>session restored</main>").into_response()
    }
}

fn flow() -> CrawlFlow {
    CrawlFlow::from_json(
        &serde_json::json!({
            "id": "forum-session",
            "title": "Forum session",
            "allowed_hosts": ["forum.example.com"],
            "auth": {
                "kind": "captured_cookies",
                "login_url": "https://forum.example.com/login"
            },
            "crawl": {
                "seeds": ["https://forum.example.com/news"],
                "scope": {"same_host": true},
                "max_pages": 1,
                "max_depth": 0,
                "min_host_delay_ms": 1000,
                "obey_robots": false
            }
        })
        .to_string(),
    )
    .expect("valid captured-cookie flow")
}

async fn database() -> (Arc<Database>, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("crawl-site-auth-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("create site auth fixture");
    let database = Arc::new(
        Database::connect(&DatabaseConfig {
            url: format!("sqlite://{}", root.join("crawl.db").display()),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .expect("open site auth database"),
    );
    (database, root)
}

#[tokio::test]
async fn imported_cookie_jar_is_sealed_filtered_and_redacted() {
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x31; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, resolver);
    let flow = flow();
    crate::services::crawl::CrawlFlowRepository::new(&database)
        .upsert_user(&flow)
        .await
        .expect("store crawl flow");
    let raw = r#"{"cookies":[
        {"name":"session","value":"private-cookie-value","domain":".example.com","path":"/admin","secure":true},
        {"name":"foreign","value":"other-private-value","domain":"other.test","path":"/"}
    ]}"#;

    sessions
        .import_cookies(&flow, raw)
        .await
        .expect("import allowed cookie");
    assert_eq!(sessions.status(&flow).await.unwrap(), AuthStatus::Ready);

    let sealed: String =
        sqlx::query_scalar("SELECT sealed_jar FROM crawl_sessions WHERE flow_id = ?")
            .bind(&flow.id)
            .fetch_one(database.pool())
            .await
            .expect("read sealed cookie jar");
    assert!(!sealed.contains("private-cookie-value"));
    assert!(!sealed.contains("other-private-value"));

    let session = sessions.session_for(&flow).await.expect("load session");
    assert_eq!(session.http_cookies(&flow.allowed_hosts).len(), 1);
    assert!(!format!("{session:?}").contains("private-cookie-value"));
    assert_eq!(
        sessions
            .invalidate(&flow.id, session.generation)
            .await
            .expect("invalidate session")
            .is_some(),
        true
    );
    assert_eq!(
        sessions.status(&flow).await.unwrap(),
        AuthStatus::NeedsLogin
    );

    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn site_session_cannot_be_used_for_another_flow() {
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x34; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, resolver);
    let owner = flow();
    crate::services::crawl::CrawlFlowRepository::new(&database)
        .upsert_user(&owner)
        .await
        .expect("store owner flow");
    sessions
        .import_cookies(
            &owner,
            r#"[{"name":"session","value":"private","domain":"forum.example.com","path":"/"}]"#,
        )
        .await
        .expect("import owner cookie");
    let session = sessions
        .session_for(&owner)
        .await
        .expect("load owner session");
    let mut other_flow = owner.clone();
    other_flow.id = "another-forum-flow".into();

    let result =
        crate::services::crawl::fetchers::build_with_session_for_tests(&other_flow, &session);
    assert!(matches!(
        result,
        Err(crate::services::crawl::fetchers::FetcherBuildError::NeedsLogin)
    ));

    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn stale_generation_cannot_invalidate_a_reimported_cookie_jar() {
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x35; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, resolver);
    let flow = flow();
    crate::services::crawl::CrawlFlowRepository::new(&database)
        .upsert_user(&flow)
        .await
        .expect("store crawl flow");
    let cookie = |value: &str| {
        serde_json::json!([{
            "name": "session",
            "value": value,
            "domain": "forum.example.com",
            "path": "/"
        }])
        .to_string()
    };
    sessions
        .import_cookies(&flow, &cookie("generation-a"))
        .await
        .expect("import first cookie generation");
    let first = sessions
        .session_for(&flow)
        .await
        .expect("load first generation");
    sessions
        .import_cookies(&flow, &cookie("generation-b"))
        .await
        .expect("import second cookie generation");

    assert_eq!(
        sessions
            .invalidate(&flow.id, first.generation)
            .await
            .expect("invalidate stale generation"),
        None
    );
    assert_eq!(sessions.status(&flow).await.unwrap(), AuthStatus::Ready);
    let second = sessions
        .session_for(&flow)
        .await
        .expect("load second generation");
    assert_ne!(first.generation, second.generation);
    assert_eq!(
        second.http_cookies(&flow.allowed_hosts)[0].value,
        "generation-b"
    );

    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn rejects_cookie_jar_larger_than_secret_input_limit() {
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x32; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, resolver);
    let flow = flow();
    let raw = serde_json::json!({"cookies": [{
        "name":"session",
        "value":"x".repeat(30_000),
        "domain":"forum.example.com",
        "path":"/"
    }]})
    .to_string();

    assert_eq!(
        sessions.import_cookies(&flow, &raw).await,
        Err(AuthError::TooLarge)
    );

    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn session_status_stops_reporting_ready_after_cookie_expiry() {
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x35; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, resolver);
    let flow = flow();
    crate::services::crawl::CrawlFlowRepository::new(&database)
        .upsert_user(&flow)
        .await
        .expect("store crawl flow");
    let expiry = chrono::Utc::now().timestamp() + 2;
    let raw = serde_json::json!([{
        "name":"session",
        "value":"short-lived",
        "domain":"forum.example.com",
        "path":"/",
        "expires":expiry
    }])
    .to_string();
    sessions
        .import_cookies(&flow, &raw)
        .await
        .expect("import expiring cookie");
    assert_eq!(sessions.status(&flow).await.unwrap(), AuthStatus::Ready);
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(
        sessions.status(&flow).await.unwrap(),
        AuthStatus::NeedsLogin
    );

    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn verifies_captured_cookie_with_redirect_and_logged_in_selector() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind verification server");
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new()
                .route("/verify", axum::routing::get(verification_page))
                .route("/login", axum::routing::get(login_page))
                .with_state(VerifyState),
        )
        .await
        .unwrap();
    });
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x33; 32]).expect("cipher"));
    let sessions = SiteSessions::new(&database, Arc::clone(&resolver));
    let repository = crate::services::crawl::CrawlFlowRepository::new(&database);
    let verify_url = format!("http://{address}/verify");
    let login_url = format!("http://{address}/login");

    for (flow_id, cookie_value, expected) in [
        ("live-session", "live", AuthStatus::Ready),
        (
            "missing-selector-session",
            "missing-selector",
            AuthStatus::NeedsLogin,
        ),
        ("redirected-session", "expired", AuthStatus::NeedsLogin),
    ] {
        let flow = CrawlFlow::from_json(
            &serde_json::json!({
                "id": flow_id,
                "title": "Verified session",
                "allowed_hosts": ["127.0.0.1"],
                "auth": {
                    "kind": "captured_cookies",
                    "login_url": login_url,
                    "verify": {
                        "url": verify_url,
                        "logged_in_selector": ".user-menu",
                        "not_redirect_to": "/login"
                    }
                },
                "crawl": {
                    "seeds": [verify_url],
                    "scope": {"same_host": true},
                    "max_pages": 1,
                    "max_depth": 0,
                    "min_host_delay_ms": 1000,
                    "obey_robots": false
                }
            })
            .to_string(),
        )
        .expect("valid verify flow");
        repository
            .upsert_user(&flow)
            .await
            .expect("store verify flow");
        let input = serde_json::json!([{
            "name":"session",
            "value":cookie_value,
            "domain":"127.0.0.1",
            "path":"/"
        }])
        .to_string();
        sessions
            .import_cookies(&flow, &input)
            .await
            .expect("import verification cookie");

        let status = match sessions.session_for(&flow).await {
            Ok(_) => AuthStatus::Ready,
            Err(AuthError::NeedsHuman) => AuthStatus::NeedsLogin,
            Err(error) => panic!("unexpected verification error: {error:?}"),
        };
        assert_eq!(status, expected);
    }

    server.abort();
    drop(sessions);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn crawl_keeps_pages_before_auth_expiry_and_deduplicates_login_notice() {
    use std::sync::atomic::Ordering;

    let state = Arc::new(CrawlState::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind crawl server");
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let state = Arc::clone(&state);
        async move {
            axum::serve(
                listener,
                axum::Router::new()
                    .route("/changed", axum::routing::get(changed_page))
                    .route("/expired", axum::routing::get(expired_page))
                    .with_state(state),
            )
            .await
            .unwrap();
        }
    });
    let (database, root) = database().await;
    let resolver: Arc<dyn SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x34; 32]).expect("cipher"));
    let wiki_root = root.join("wiki");
    let wiki = Arc::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(&wiki_root))
            .open()
            .unwrap(),
    );
    let hub = crate::services::notification_hub::NotificationHub::with_default_adapters(
        (*database).clone(),
        Arc::clone(&resolver),
    );
    let service = crate::services::crawl::CrawlService::new(
        Arc::clone(&database),
        Arc::clone(&resolver),
        Some(Arc::clone(&wiki)),
        tokio_util::sync::CancellationToken::new(),
    )
    .with_notification_hub(Some(hub));
    let flow = CrawlFlow::from_json(
        &serde_json::json!({
            "id": "e2e-cookie-crawl",
            "title": "Cookie protected crawl",
            "allowed_hosts": ["127.0.0.1"],
            "auth": {
                "kind": "captured_cookies",
                "login_url": format!("http://{address}/login")
            },
            "crawl": {
                "seeds": [
                    format!("http://{address}/changed"),
                    format!("http://{address}/expired")
                ],
                "scope": {"same_host": true},
                "max_pages": 2,
                "max_depth": 0,
                "min_host_delay_ms": 1000,
                "obey_robots": false
            }
        })
        .to_string(),
    )
    .expect("valid cookie flow");
    service.save_flow(&flow).await.expect("save flow");
    service
        .set_enabled(&flow.id, true)
        .await
        .expect("enable flow");
    service
        .import_cookies(
            &flow.id,
            r#"[{"name":"session","value":"live","domain":"127.0.0.1","path":"/"}]"#,
        )
        .await
        .expect("import cookie");

    let first = service
        .run(&flow.id, crate::services::crawl::CrawlRunTrigger::Manual)
        .await
        .expect("run cookie flow");
    assert_eq!(first.status, "needs_login");
    assert_eq!(first.stop_reason.as_deref(), Some("auth_required"));
    assert_eq!(
        state.changed_calls.load(Ordering::SeqCst),
        1,
        "the changed page is fetched once"
    );
    assert_eq!(
        state.expired_calls.load(Ordering::SeqCst),
        1,
        "the expired endpoint does not receive a third request"
    );
    let published_path = root
        .join("wiki/sources")
        .join(super::super::publish::wiki_path(
            &flow.id,
            &url::Url::parse(&format!("http://{address}/changed")).unwrap(),
        ));
    let published = tokio::fs::read_to_string(published_path)
        .await
        .expect("publish changed page from the first attempt");
    assert!(published.contains("Updated private article"));
    assert!(published.contains("authenticated: true"));

    let sealed: String =
        sqlx::query_scalar("SELECT sealed_jar FROM crawl_sessions WHERE flow_id = ?")
            .bind(&flow.id)
            .fetch_one(database.pool())
            .await
            .expect("read sealed cookie jar");
    assert!(!sealed.contains("live"));

    service
        .import_cookies(
            &flow.id,
            r#"[{"name":"session","value":"live","domain":"127.0.0.1","path":"/"}]"#,
        )
        .await
        .expect("reimport current cookie");
    let second = service
        .run(&flow.id, crate::services::crawl::CrawlRunTrigger::Manual)
        .await
        .expect("run with reimported cookie");
    assert_eq!(second.status, "finished");
    assert_eq!(
        second.unchanged, 1,
        "the earlier changed page is now unchanged"
    );
    assert_eq!(state.changed_calls.load(Ordering::SeqCst), 2);
    assert_eq!(state.expired_calls.load(Ordering::SeqCst), 2);
    let notification_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications_inbox WHERE dedup_key LIKE 'crawl_needs_login:e2e-cookie-crawl:%'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count needs-login notifications");
    assert_eq!(notification_count, 1);

    server.abort();
    drop(service);
    drop(wiki);
    drop(database);
    let _ = tokio::fs::remove_dir_all(root).await;
}
