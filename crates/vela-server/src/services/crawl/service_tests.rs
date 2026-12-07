use super::*;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use crate::{
    config::DatabaseConfig,
    database::{
        Database,
        secrets::{SecretRef, SecretResolveError, SecretResolver, SecretValue},
    },
};

#[derive(Default)]
struct RequestState {
    calls: AtomicUsize,
    active: AtomicUsize,
    max_active: AtomicUsize,
    saw_auth: AtomicUsize,
    missed_auth: AtomicUsize,
    redirect_port: AtomicUsize,
    slow_ms: u64,
}

async fn page(State(state): State<Arc<RequestState>>, headers: HeaderMap) -> Response {
    state.calls.fetch_add(1, Ordering::SeqCst);
    let current = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_active.fetch_max(current, Ordering::SeqCst);
    if headers
        .get("x-api-key")
        .is_some_and(|value| value == "test-token")
    {
        state.saw_auth.fetch_add(1, Ordering::SeqCst);
    } else if state.saw_auth.load(Ordering::SeqCst) > 0 {
        state.missed_auth.fetch_add(1, Ordering::SeqCst);
    }
    if state.slow_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(state.slow_ms)).await;
    }
    state.active.fetch_sub(1, Ordering::SeqCst);
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|value| value == "\"v1\"")
    {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let mut response =
        "<html><body><main><h1>Live title</h1><p>Stable content</p></main></body></html>"
            .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "text/html; charset=utf-8".parse().unwrap(),
    );
    response
        .headers_mut()
        .insert(header::ETAG, "\"v1\"".parse().unwrap());
    response
}

async fn redirect_to_localhost(
    State(state): State<Arc<RequestState>>,
    headers: HeaderMap,
) -> Response {
    if headers
        .get("x-api-key")
        .is_some_and(|value| value == "test-token")
    {
        state.saw_auth.fetch_add(1, Ordering::SeqCst);
    }
    let mut response = StatusCode::FOUND.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        format!(
            "http://localhost:{}/page",
            state.redirect_port.load(Ordering::SeqCst)
        )
        .parse()
        .unwrap(),
    );
    response
}

#[derive(Default)]
struct TestResolver;

impl SecretResolver for TestResolver {
    fn resolve(&self, _: &SecretRef) -> Result<SecretValue, SecretResolveError> {
        Ok(SecretValue::new("test-token".into()))
    }

    fn seal(&self, _: &SecretValue, _: &str) -> Result<String, SecretResolveError> {
        Ok("test-sealed-record".into())
    }
}

async fn fixture(routes: Router) -> (CrawlService, Arc<Database>, Arc<wiki::Wiki>, String, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _task = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });

    let root = std::env::temp_dir().join(format!("crawl-service-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let db_path = root.join("crawl.db");
    let database = Arc::new(
        Database::connect(&DatabaseConfig {
            url: format!("sqlite://{}", db_path.display()),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .unwrap(),
    );
    let wiki_root = root.join("wiki");
    let wiki = Arc::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(&wiki_root))
            .open()
            .unwrap(),
    );
    let stopping = CancellationToken::new();
    let service = CrawlService::new(
        Arc::clone(&database),
        Arc::new(TestResolver),
        Some(Arc::clone(&wiki)),
        stopping,
    );
    (
        service,
        database,
        wiki,
        addr.to_string(),
        root.to_string_lossy().to_string(),
    )
}

fn flow(id: &str, url: &str, auth: &str) -> CrawlFlow {
    let document = serde_json::json!({
        "id":id,
        "title":"Local crawl fixture",
        "allowed_hosts":["127.0.0.1"],
        "auth":serde_json::from_str::<serde_json::Value>(auth).unwrap(),
        "crawl":{
            "seeds":[url],
            "scope":{"same_host":true},
            "max_pages":1,
            "max_depth":0,
            "min_host_delay_ms":1000,
            "obey_robots":false,
            "content_selector":"main"
        }
    });
    CrawlFlow::from_json(&document.to_string()).unwrap()
}

async fn save_enabled(service: &CrawlService, flow: &CrawlFlow) {
    service.save_flow(flow).await.unwrap();
    service.set_enabled(&flow.id, true).await.unwrap();
}

#[tokio::test]
async fn run_publishes_markdown_and_second_unchanged_run_does_not_rewrite() {
    let state = Arc::new(RequestState::default());
    let app = Router::new()
        .route("/page", get(page))
        .with_state(Arc::clone(&state));
    let (service, database, wiki, address, root) = fixture(app).await;
    let page_url = format!("http://{address}/page");
    let flow = flow("local-crawl", &page_url, r#"{"kind":"none"}"#);
    save_enabled(&service, &flow).await;

    let first = service
        .run(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(first.status, "finished");
    assert_eq!(first.changed, 1);
    let wiki_path = std::path::Path::new(&root)
        .join("wiki/sources")
        .join(publish::wiki_path(
            &flow.id,
            &url::Url::parse(&page_url).unwrap(),
        ));
    let before = tokio::fs::read_to_string(&wiki_path).await.unwrap();
    assert!(before.contains("source_url:"));
    assert!(before.contains("crawl_flow: \"local-crawl\""));
    assert!(before.contains("# Live title"));
    assert!(before.contains("authenticated: false"));

    let second = service
        .run(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(second.status, "finished");
    assert_eq!(second.changed, 0);
    assert_eq!(second.unchanged, 1);
    assert_eq!(tokio::fs::read_to_string(&wiki_path).await.unwrap(), before);
    let runs = service.runs(&flow.id, 10).await.unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].changed, 0);
    assert_eq!(runs[0].status, "finished");
    assert_eq!(state.calls.load(Ordering::SeqCst), 2);

    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn header_credential_is_scoped_to_allowed_host_after_redirect() {
    let state = Arc::new(RequestState::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    state
        .redirect_port
        .store(addr.port() as usize, Ordering::SeqCst);
    let app = Router::new()
        .route("/start", get(redirect_to_localhost))
        .route("/page", get(page))
        .with_state(Arc::clone(&state));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let root = std::env::temp_dir().join(format!("crawl-auth-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let database = Arc::new(
        Database::connect(&DatabaseConfig {
            url: format!("sqlite://{}", root.join("crawl.db").display()),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .unwrap(),
    );
    let wiki = Arc::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(root.join("wiki")))
            .open()
            .unwrap(),
    );
    let service = CrawlService::new(
        Arc::clone(&database),
        Arc::new(TestResolver),
        Some(Arc::clone(&wiki)),
        CancellationToken::new(),
    );
    let flow = flow(
        "header-crawl",
        &format!("http://{addr}/start"),
        r#"{"kind":"header","header":"x-api-key"}"#,
    );
    save_enabled(&service, &flow).await;
    service
        .set_credential(&flow.id, "test-sealed-record")
        .await
        .unwrap();
    let report = service
        .run(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(report.changed, 1);
    assert_eq!(state.saw_auth.load(Ordering::SeqCst), 1);
    assert_eq!(state.missed_auth.load(Ordering::SeqCst), 1);
    let content = std::fs::read_to_string(std::path::Path::new(&root).join("wiki/sources").join(
        publish::wiki_path(
            &flow.id,
            &url::Url::parse(&format!("http://{addr}/start")).unwrap(),
        ),
    ))
    .unwrap();
    assert!(content.contains("authenticated: true"));

    server.abort();
    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn queued_flow_rejects_duplicate_and_global_admission_serializes_different_flows() {
    let state = Arc::new(RequestState {
        slow_ms: 20,
        ..Default::default()
    });
    let app = Router::new()
        .route("/page", get(page))
        .with_state(Arc::clone(&state));
    let (service, database, wiki, address, root) = fixture(app).await;
    let page_url = format!("http://{address}/page");
    let first = flow("first-flow", &page_url, r#"{"kind":"none"}"#);
    let second = flow("second-flow", &page_url, r#"{"kind":"none"}"#);
    save_enabled(&service, &first).await;
    save_enabled(&service, &second).await;

    let first_run = service
        .enqueue(&first.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(
        service.enqueue(&first.id, CrawlRunTrigger::Manual).await,
        Err(CrawlServiceError::ActiveRun)
    );
    let second_run = service
        .enqueue(&second.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    let (first_result, second_result) = tokio::join!(
        service.execute_queued(&first_run),
        service.execute_queued(&second_run),
    );
    first_result.unwrap();
    second_result.unwrap();
    assert_eq!(state.max_active.load(Ordering::SeqCst), 1);
    assert_eq!(
        service
            .run_record(&first_run)
            .await
            .unwrap()
            .unwrap()
            .status,
        "finished"
    );
    assert_eq!(
        service
            .run_record(&second_run)
            .await
            .unwrap()
            .unwrap()
            .status,
        "finished"
    );

    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn publish_failure_is_counted_and_content_remains_retryable() {
    let state = Arc::new(RequestState::default());
    let app = Router::new()
        .route("/page", get(page))
        .with_state(Arc::clone(&state));
    let (service, database, wiki, address, root) = fixture(app).await;
    let page_url = format!("http://{address}/page");
    let flow = flow("retry-flow", &page_url, r#"{"kind":"none"}"#);
    save_enabled(&service, &flow).await;
    let crawl_root = std::path::Path::new(&root)
        .join("wiki/sources")
        .join("crawl");
    tokio::fs::create_dir_all(&crawl_root).await.unwrap();
    let blocker = crawl_root.join(&flow.id);
    tokio::fs::write(&blocker, "blocks directory creation")
        .await
        .unwrap();

    let failed = service
        .run(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(failed.status, "finished");
    assert_eq!(failed.changed, 0);
    assert_eq!(failed.failed, 1);
    assert_eq!(failed.stop_reason.as_deref(), Some("publish_failed"));
    tokio::fs::remove_file(&blocker).await.unwrap();

    let retried = service
        .run(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(retried.status, "finished");
    assert_eq!(retried.changed, 1);
    assert_eq!(retried.failed, 0);
    assert!(
        std::path::Path::new(&root)
            .join("wiki/sources")
            .join(publish::wiki_path(
                &flow.id,
                &url::Url::parse(&page_url).unwrap(),
            ))
            .exists()
    );

    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn startup_recovery_marks_queued_runs_interrupted() {
    let state = Arc::new(RequestState::default());
    let app = Router::new()
        .route("/page", get(page))
        .with_state(Arc::clone(&state));
    let (service, database, wiki, address, root) = fixture(app).await;
    let flow = flow(
        "interrupted-flow",
        &format!("http://{address}/page"),
        r#"{"kind":"none"}"#,
    );
    save_enabled(&service, &flow).await;
    let run_id = service
        .enqueue(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();

    service.recover_interrupted().await.unwrap();
    let run = service.run_record(&run_id).await.unwrap().unwrap();
    assert_eq!(run.status, "interrupted");
    assert_eq!(run.stop_reason.as_deref(), Some("server_restart"));

    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn failed_execution_finishes_the_run_so_the_flow_can_run_again() {
    let (service, database, wiki, address, root) = fixture(Router::new()).await;
    let flow = flow(
        "broken-session-flow",
        &format!("http://{address}/page"),
        r#"{"kind":"captured_cookies","login_url":"http://127.0.0.1/login"}"#,
    );
    save_enabled(&service, &flow).await;
    sqlx::query(
        "INSERT INTO crawl_sessions (flow_id, sealed_jar, captured_at, state) \
         VALUES (?, 'not-a-sealed-jar', 1, 'ready')",
    )
    .bind(&flow.id)
    .execute(database.pool())
    .await
    .unwrap();

    let run_id = service
        .enqueue(&flow.id, CrawlRunTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(
        service.execute_queued(&run_id).await,
        Err(CrawlServiceError::Unavailable)
    );
    let run = service.run_record(&run_id).await.unwrap().unwrap();
    assert_eq!(run.status, "finished");
    assert_eq!(run.error.as_deref(), Some("unavailable"));
    assert!(
        service
            .enqueue(&flow.id, CrawlRunTrigger::Manual)
            .await
            .is_ok()
    );

    drop(service);
    drop(database);
    drop(wiki);
    let _ = std::fs::remove_dir_all(root);
}
