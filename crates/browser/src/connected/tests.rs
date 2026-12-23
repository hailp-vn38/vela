use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::HeaderMap,
    response::IntoResponse,
    routing::get,
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use super::{BrowserCapabilities, ConnectedBrowser};
use crate::{Browser, BrowserRole, SessionRequest, WaitUntil};

struct FakeState {
    host_headers: Mutex<Vec<String>>,
    connections: AtomicUsize,
    closed_connections: AtomicUsize,
    schema_probes: AtomicUsize,
    disposed_contexts: Mutex<Vec<String>>,
    methods: Mutex<Vec<String>>,
    close_first_after_setup: bool,
    schema_supported: bool,
    lp_supported: bool,
}

struct FakeServer {
    endpoint: String,
    state: Arc<FakeState>,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

async fn fake_server(close_first_after_setup: bool) -> FakeServer {
    fake_server_with_lp(close_first_after_setup, true, false).await
}

async fn fake_server_with(close_first_after_setup: bool, schema_supported: bool) -> FakeServer {
    fake_server_with_lp(close_first_after_setup, schema_supported, false).await
}

async fn fake_server_with_lp(
    close_first_after_setup: bool,
    schema_supported: bool,
    lp_supported: bool,
) -> FakeServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let state = Arc::new(FakeState {
        host_headers: Mutex::new(Vec::new()),
        connections: AtomicUsize::new(0),
        closed_connections: AtomicUsize::new(0),
        schema_probes: AtomicUsize::new(0),
        disposed_contexts: Mutex::new(Vec::new()),
        methods: Mutex::new(Vec::new()),
        close_first_after_setup,
        schema_supported,
        lp_supported,
    });
    let router = Router::new()
        .route("/json/version", get(discovery))
        .route("/devtools/browser/test", get(websocket))
        .with_state(Arc::clone(&state));
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let task = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(stop.cancelled_owned())
            .await
            .unwrap();
    });
    FakeServer {
        endpoint: format!("http://{address}"),
        state,
        shutdown,
        task,
    }
}

impl FakeServer {
    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap();
    }
}

async fn discovery(State(state): State<Arc<FakeState>>, headers: HeaderMap) -> impl IntoResponse {
    record_host(&state, &headers);
    axum::Json(json!({
        // The adapter must discard this host and port and use the configured endpoint.
        "webSocketDebuggerUrl": "ws://remote-host.invalid:91/devtools/browser/test"
    }))
}

async fn websocket(
    State(state): State<Arc<FakeState>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> impl IntoResponse {
    record_host(&state, &headers);
    let connection_number = state.connections.fetch_add(1, Ordering::SeqCst);
    upgrade.on_upgrade(move |socket| async move {
        serve_cdp(socket, Arc::clone(&state), connection_number).await;
        state.closed_connections.fetch_add(1, Ordering::SeqCst);
    })
}

fn record_host(state: &FakeState, headers: &HeaderMap) {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    state
        .host_headers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(host);
}

async fn serve_cdp(mut socket: WebSocket, state: Arc<FakeState>, connection_number: usize) {
    let mut session_number = 0;
    while let Some(Ok(Message::Text(text))) = socket.recv().await {
        let command: Value = serde_json::from_str(text.as_str()).unwrap();
        state
            .methods
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(command["method"].as_str().unwrap().to_string());
        if !state.schema_supported && command["method"] == "Schema.getDomains" {
            let response = json!({
                "id": command["id"],
                "error": {"code": -32601, "message": "Unknown domain: Schema"}
            });
            if socket
                .send(Message::Text(response.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
            continue;
        }
        // Lightpanda refuses a second context on the same connection.
        if state.lp_supported
            && session_number > 0
            && command["method"] == "Target.createBrowserContext"
        {
            let response = json!({
                "id": command["id"],
                "error": {"code": -32000, "message": "Cannot have more than one browser context at a time"}
            });
            let _ = socket
                .send(Message::Text(response.to_string().into()))
                .await;
            continue;
        }
        if !state.lp_supported && command["method"] == "LP.version" {
            let response = json!({
                "id": command["id"],
                "error": {"code": -32601, "message": "Unknown domain: LP"}
            });
            if socket
                .send(Message::Text(response.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
            continue;
        }
        let result = match command["method"].as_str().unwrap() {
            "Target.getBrowserContexts" => {
                if connection_number == 0 {
                    json!({"browserContextIds": ["orphan-a", "orphan-b"]})
                } else {
                    json!({"browserContextIds": []})
                }
            }
            "Target.disposeBrowserContext" => {
                state
                    .disposed_contexts
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(
                        command["params"]["browserContextId"]
                            .as_str()
                            .unwrap()
                            .to_string(),
                    );
                json!({})
            }
            "Schema.getDomains" => {
                state.schema_probes.fetch_add(1, Ordering::SeqCst);
                json!({"domains": [
                    {
                        "name": "Fetch",
                        "commands": [
                            {"name": "enable"},
                            {"name": "failRequest"},
                            {"name": "continueRequest"}
                        ]
                    },
                    {
                        "name": "Page",
                        "commands": [{"name": "setLifecycleEventsEnabled"}],
                        "events": [{"name": "lifecycleEvent"}]
                    },
                    {"name": "Network", "commands": [{"name": "getCookies"}]},
                    {"name": "Storage", "commands": [{"name": "getCookies"}]}
                ]})
            }
            "Target.createBrowserContext" => {
                session_number += 1;
                json!({"browserContextId": format!("context-{connection_number}-{session_number}")})
            }
            "Target.createTarget" => json!({"targetId": format!("target-{session_number}")}),
            "Target.attachToTarget" => json!({"sessionId": format!("session-{session_number}")}),
            "Runtime.evaluate" => {
                json!({"result": {"type": "string", "value": "https://example.test/final"}})
            }
            _ => json!({}),
        };
        let response = Message::Text(
            json!({"id": command["id"], "result": result})
                .to_string()
                .into(),
        );
        if socket.send(response).await.is_err() {
            return;
        }
        if state.close_first_after_setup
            && connection_number == 0
            && command["method"] == "Page.setLifecycleEventsEnabled"
        {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    }
}

fn request() -> SessionRequest {
    SessionRequest {
        role: BrowserRole::Crawl,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: Vec::new(),
    }
}

#[tokio::test]
async fn connected_browser_discovers_rewrites_host_cleans_contexts_and_caches_capabilities() {
    let server = fake_server(false).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let first = browser.open_session(request()).await.unwrap();
    first.close().await;
    let second = browser.open_session(request()).await.unwrap();
    second.close().await;

    let connected = browser.state.lock().await;
    assert_eq!(
        connected.as_ref().unwrap().capabilities,
        BrowserCapabilities {
            fetch: true,
            fetch_continue_request: true,
            lifecycle_events: true,
            storage_cookies: true,
            network_cookies: true,
            lp: false,
        }
    );
    drop(connected);
    assert_eq!(server.state.schema_probes.load(Ordering::SeqCst), 1);
    assert_eq!(
        server
            .state
            .disposed_contexts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .filter(|context| context.starts_with("orphan-"))
            .count(),
        2
    );
    let hosts = server
        .state
        .host_headers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert_eq!(hosts.len(), 2);
    let expected_host = format!("localhost:{}", server.endpoint.rsplit(':').next().unwrap());
    assert!(hosts.iter().all(|host| *host == expected_host));
    server.stop().await;
}

#[tokio::test]
async fn connected_browser_probes_lp_without_schema_and_disables_calls_when_lp_is_absent() {
    let server = fake_server_with_lp(false, false, false).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let session = browser.open_session(request()).await.unwrap();
    let result = session.page_markdown(Some("article"), 200_000).await;
    assert!(matches!(result, Err(crate::BrowserError::Unavailable(_))));
    assert!(matches!(
        session.page_status().await,
        Err(crate::BrowserError::Unavailable(_))
    ));
    assert!(matches!(
        session.limit_loading().await,
        Err(crate::BrowserError::Unavailable(_))
    ));
    session.close().await;

    let methods = server
        .state
        .methods
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert_eq!(
        methods
            .iter()
            .filter(|method| *method == "LP.version")
            .count(),
        1
    );
    assert!(
        !methods
            .iter()
            .any(|method| method.starts_with("LP.") && method != "LP.version")
    );
    server.stop().await;
}

#[tokio::test]
async fn connected_browser_detects_lp_even_when_schema_is_unavailable() {
    let server = fake_server_with_lp(false, false, true).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let session = browser.open_session(request()).await.unwrap();
    assert_eq!(session.page_status().await.unwrap(), Default::default());
    session.close().await;
    server.stop().await;
}

#[tokio::test]
async fn lightpanda_sessions_run_side_by_side_and_release_their_connections() {
    let server = fake_server_with_lp(false, false, true).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let first = browser.open_session(request()).await.unwrap();
    let second = browser.open_session(request()).await.unwrap();
    assert_eq!(server.state.connections.load(Ordering::SeqCst), 2);
    first.close().await;
    second.close().await;
    drop((first, second));

    tokio::time::timeout(Duration::from_secs(3), async {
        while server.state.closed_connections.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("closed sessions should release their connections");
    server.stop().await;
}

#[tokio::test]
async fn connected_browser_tries_features_when_schema_domain_is_missing() {
    let server = fake_server_with(false, false).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let session = browser
        .open_session(SessionRequest {
            role: BrowserRole::SiteAuth,
            cookies: Vec::new(),
            block_resources: Vec::new(),
            allowed_hosts: vec!["example.test".into()],
        })
        .await
        .unwrap();
    session.close().await;

    let methods = server
        .state
        .methods
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert!(methods.iter().any(|method| method == "Fetch.enable"));
    assert!(
        methods
            .iter()
            .any(|method| method == "Page.setLifecycleEventsEnabled")
    );
    server.stop().await;
}

#[tokio::test]
async fn connected_browser_marks_lost_sessions_crashed_and_rediscovers_on_reconnect() {
    let server = fake_server(true).await;
    let browser = ConnectedBrowser::new(&server.endpoint).unwrap();

    let stale = browser.open_session(request()).await.unwrap();
    let failure = stale
        .navigate(
            "https://example.test/start",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
    assert_eq!(failure, crate::BrowserError::Crashed);
    stale.close().await;

    let recovered = browser.open_session(request()).await.unwrap();
    recovered.close().await;

    assert_eq!(server.state.connections.load(Ordering::SeqCst), 2);
    assert_eq!(server.state.schema_probes.load(Ordering::SeqCst), 2);
    server.stop().await;
}

#[tokio::test]
async fn connected_browser_times_out_when_websocket_handshake_hangs() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handshakes = Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        .route(
            "/json/version",
            get(|| async {
                axum::Json(json!({"webSocketDebuggerUrl": "ws://localhost/devtools/browser/test"}))
            }),
        )
        .route(
            "/devtools/browser/test",
            get(|State(handshakes): State<Arc<AtomicUsize>>| async move {
                handshakes.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<()>().await;
            }),
        )
        .with_state(Arc::clone(&handshakes));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let browser = ConnectedBrowser::new(&format!("http://{address}")).unwrap();

    let open = tokio::spawn(async move { browser.open_session(request()).await.map(|_| ()) });
    while handshakes.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Only the hanging handshake is left; let virtual time run out its timeout.
    tokio::time::pause();
    let result = tokio::time::timeout(Duration::from_secs(60), open)
        .await
        .expect("connecting must be bounded by a timeout")
        .unwrap();

    assert!(matches!(result, Err(crate::BrowserError::Unavailable(_))));
    server.abort();
}
