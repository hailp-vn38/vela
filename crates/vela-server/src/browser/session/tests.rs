use std::{future::Future, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

use super::{BrowserCapabilities, CdpBrowserSession};
use crate::browser::{
    BrowserError, BrowserRole, BrowserSession, CdpConnection, ResourceKind, SessionRequest,
    WaitUntil,
};

type TestSocket = WebSocketStream<tokio::net::TcpStream>;

async fn fake_browser<F, Fut>(handler: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: FnOnce(TestSocket) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        handler(accept_async(stream).await.unwrap()).await;
    });
    (format!("ws://{addr}/devtools/browser/test"), task)
}

async fn next_command(socket: &mut TestSocket, method: &str) -> Value {
    let message = socket.next().await.unwrap().unwrap();
    let Message::Text(text) = message else {
        panic!("expected a CDP command");
    };
    let command: Value = serde_json::from_str(text.as_str()).unwrap();
    assert_eq!(command["method"], method);
    command
}

async fn send_response(socket: &mut TestSocket, command: &Value, result: Value) {
    socket
        .send(Message::Text(
            json!({"id": command["id"], "result": result})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
}

async fn send_command_error(socket: &mut TestSocket, command: &Value, code: i64) {
    socket
        .send(Message::Text(
            json!({
                "id": command["id"],
                "error": {
                    "code": code,
                    "message": if code == -31998 { "InvalidParams" } else { "unsupported" }
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
}

async fn send_event(socket: &mut TestSocket, method: &str, params: Value) {
    socket
        .send(Message::Text(
            json!({"sessionId": "session-1", "method": method, "params": params})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
}

async fn create_session(socket: &mut TestSocket) {
    let context = next_command(socket, "Target.createBrowserContext").await;
    assert_eq!(context["params"]["disposeOnDetach"], true);
    send_response(socket, &context, json!({"browserContextId": "context-1"})).await;

    let target = next_command(socket, "Target.createTarget").await;
    assert_eq!(target["params"]["browserContextId"], "context-1");
    assert_eq!(target["params"]["url"], "about:blank");
    send_response(socket, &target, json!({"targetId": "target-1"})).await;

    let attached = next_command(socket, "Target.attachToTarget").await;
    assert_eq!(attached["params"]["targetId"], "target-1");
    assert_eq!(attached["params"]["flatten"], true);
    send_response(socket, &attached, json!({"sessionId": "session-1"})).await;

    for method in ["Page.enable", "Runtime.enable", "Network.enable"] {
        let command = next_command(socket, method).await;
        assert_eq!(command["sessionId"], "session-1");
        send_response(socket, &command, json!({})).await;
    }
}

async fn enable_lifecycle_events(socket: &mut TestSocket) {
    let command = next_command(socket, "Page.setLifecycleEventsEnabled").await;
    assert_eq!(command["params"]["enabled"], true);
    send_response(socket, &command, json!({})).await;
}

fn request() -> SessionRequest {
    SessionRequest {
        role: BrowserRole::Trusted,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: Vec::new(),
    }
}

fn site_auth_request() -> SessionRequest {
    SessionRequest {
        role: BrowserRole::SiteAuth,
        cookies: Vec::new(),
        block_resources: vec![ResourceKind::Image],
        allowed_hosts: vec!["example.test".into()],
    }
}

#[tokio::test]
async fn browser_session_uses_one_flattened_target_and_disposes_its_context_once() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        assert_eq!(navigate["sessionId"], "session-1");
        assert_eq!(navigate["params"]["url"], "https://example.test/start");
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/start"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        assert_eq!(evaluate["sessionId"], "session-1");
        assert_eq!(evaluate["params"]["expression"], "location.href");
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/final"}}),
        )
        .await;

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        assert_eq!(dispose["params"]["browserContextId"], "context-1");
        send_response(&mut socket, &dispose, json!({})).await;

        assert!(
            tokio::time::timeout(Duration::from_millis(50), socket.next())
                .await
                .is_err()
        );
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();

    let page = session
        .navigate(
            "https://example.test/start",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(page.http_status, None);
    assert_eq!(page.final_url, "https://example.test/final");

    session.close().await;
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_calls_typed_lp_markdown_status_and_loading_methods() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;

        let dump = next_command(&mut socket, "LP.dump").await;
        assert_eq!(dump["params"]["format"], "markdown");
        assert_eq!(dump["params"]["selector"], "article");
        assert_eq!(dump["params"]["maxBytes"], 1000);
        send_response(&mut socket, &dump, json!({"content": "Article body"})).await;

        let markdown = next_command(&mut socket, "LP.getMarkdown").await;
        assert_eq!(markdown["params"], json!({}));
        send_response(&mut socket, &markdown, json!({"markdown": "Full page"})).await;

        let status = next_command(&mut socket, "LP.getPageStatus").await;
        assert_eq!(status["params"], json!({}));
        send_response(
            &mut socket,
            &status,
            json!({
                "httpStatus": 403,
                "botChallenge": "cloudflare",
                "navigateError": "blocked"
            }),
        )
        .await;

        let loading = next_command(&mut socket, "LP.configureLoading").await;
        assert_eq!(loading["params"], json!({"images": false, "media": false}));
        send_response(&mut socket, &loading, json!({})).await;

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request(),
        BrowserCapabilities {
            lp: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        session.page_markdown(Some("article"), 1000).await.unwrap(),
        Some("Article body".into())
    );
    assert_eq!(
        session.page_markdown(None, 1000).await.unwrap(),
        Some("Full page".into())
    );
    assert_eq!(
        session.page_status().await.unwrap(),
        crate::browser::BrowserPageStatus {
            http_status: Some(403),
            bot_challenge: Some("cloudflare".into()),
            navigate_error: Some("blocked".into()),
        }
    );
    session.limit_loading().await.unwrap();
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_maps_lp_invalid_selector_to_none() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;

        let dump = next_command(&mut socket, "LP.dump").await;
        send_command_error(&mut socket, &dump, -31998).await;

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request(),
        BrowserCapabilities {
            lp: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(
        session.page_markdown(Some("article"), 1000).await.unwrap(),
        None
    );
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_uses_the_session_the_engine_auto_attached() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let context = next_command(&mut socket, "Target.createBrowserContext").await;
        send_response(
            &mut socket,
            &context,
            json!({"browserContextId": "context-1"}),
        )
        .await;
        let target = next_command(&mut socket, "Target.createTarget").await;
        // Engines that auto-attach announce the page session before answering createTarget;
        // a second attach would leave the page with two sessions.
        socket
            .send(Message::Text(
                json!({
                    "method": "Target.attachedToTarget",
                    "params": {
                        "sessionId": "auto-session",
                        "targetInfo": {"targetId": "target-1", "type": "page"},
                        "waitingForDebugger": false
                    }
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        send_response(&mut socket, &target, json!({"targetId": "target-1"})).await;
        for method in ["Page.enable", "Runtime.enable", "Network.enable"] {
            let command = next_command(&mut socket, method).await;
            assert_eq!(command["sessionId"], "auto-session");
            send_response(&mut socket, &command, json!({})).await;
        }
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request(),
        BrowserCapabilities::default(),
    )
    .await
    .unwrap();
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_drop_schedules_best_effort_context_cleanup() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let dispose = tokio::time::timeout(
            Duration::from_secs(1),
            next_command(&mut socket, "Target.disposeBrowserContext"),
        )
        .await
        .unwrap();
        assert_eq!(dispose["params"]["browserContextId"], "context-1");
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();

    drop(session);

    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_committed_waits_for_main_frame_navigation_event() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;

        let event_delay = tokio::time::sleep(Duration::from_millis(80));
        tokio::pin!(event_delay);
        loop {
            tokio::select! {
                _ = &mut event_delay => {
                    send_event(&mut socket, "Page.frameNavigated", json!({
                        "frame": {
                            "id": "frame-1",
                            "loaderId": "loader-1",
                            "url": "https://example.test/redirected"
                        }
                    })).await;
                    break;
                }
                message = socket.next() => {
                    let Message::Text(text) = message.unwrap().unwrap() else {
                        panic!("expected a CDP command");
                    };
                    let command: Value = serde_json::from_str(text.as_str()).unwrap();
                    assert_eq!(command["method"], "Runtime.evaluate");
                    send_response(&mut socket, &command, json!({
                        "result": {"type": "string", "value": "https://example.test/redirected"}
                    })).await;
                }
            }
        }

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({
                "result": {"type": "string", "value": "https://example.test/redirected"}
            }),
        )
        .await;

        let dispose = tokio::time::timeout(
            Duration::from_secs(1),
            next_command(&mut socket, "Target.disposeBrowserContext"),
        )
        .await
        .unwrap();
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();
    let navigating = {
        let session = Arc::clone(&session);
        tokio::spawn(async move {
            session
                .navigate(
                    "https://example.test/start",
                    WaitUntil::Committed,
                    Duration::from_secs(1),
                )
                .await
        })
    };

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !navigating.is_finished(),
        "Committed must wait for Page.frameNavigated"
    );
    let page = navigating.await.unwrap().unwrap();
    assert_eq!(page.final_url, "https://example.test/redirected");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_dom_content_loaded_waits_for_matching_loader_event() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        enable_lifecycle_events(&mut socket).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;

        let event_delay = tokio::time::sleep(Duration::from_millis(80));
        tokio::pin!(event_delay);
        loop {
            tokio::select! {
                _ = &mut event_delay => {
                    send_event(&mut socket, "Page.lifecycleEvent", json!({
                        "frameId": "frame-1",
                        "loaderId": "stale-loader",
                        "name": "DOMContentLoaded"
                    })).await;
                    send_event(&mut socket, "Page.lifecycleEvent", json!({
                        "frameId": "frame-1",
                        "loaderId": "loader-1",
                        "name": "init"
                    })).await;
                    send_event(&mut socket, "Page.lifecycleEvent", json!({
                        "frameId": "frame-1",
                        "loaderId": "loader-1",
                        "name": "DOMContentLoaded"
                    })).await;
                    break;
                }
                message = socket.next() => {
                    let Message::Text(text) = message.unwrap().unwrap() else {
                        panic!("expected a CDP command");
                    };
                    let command: Value = serde_json::from_str(text.as_str()).unwrap();
                    assert_eq!(command["method"], "Runtime.evaluate");
                    send_response(&mut socket, &command, json!({
                        "result": {"type": "string", "value": "https://example.test/document"}
                    })).await;
                }
            }
        }

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/document"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request(),
        BrowserCapabilities {
            lifecycle_events: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();
    let navigating = {
        let session = Arc::clone(&session);
        tokio::spawn(async move {
            session
                .navigate(
                    "https://example.test/document",
                    WaitUntil::DomContentLoaded,
                    Duration::from_secs(1),
                )
                .await
        })
    };

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !navigating.is_finished(),
        "DomContentLoaded must wait for the requested loader"
    );
    let page = navigating.await.unwrap().unwrap();
    assert_eq!(page.final_url, "https://example.test/document");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_dom_content_loaded_uses_event_when_lifecycle_is_unavailable() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;

        let event_delay = tokio::time::sleep(Duration::from_millis(80));
        tokio::pin!(event_delay);
        loop {
            tokio::select! {
                _ = &mut event_delay => {
                    send_event(&mut socket, "Page.frameNavigated", json!({
                        "frame": {
                            "id": "frame-1",
                            "loaderId": "loader-1",
                            "url": "https://example.test/document"
                        }
                    })).await;
                    send_event(&mut socket, "Page.domContentEventFired", json!({})).await;
                    break;
                }
                message = socket.next() => {
                    let Message::Text(text) = message.unwrap().unwrap() else {
                        panic!("expected a CDP command");
                    };
                    let command: Value = serde_json::from_str(text.as_str()).unwrap();
                    assert_eq!(command["method"], "Runtime.evaluate");
                    send_response(&mut socket, &command, json!({
                        "result": {"type": "string", "value": "https://example.test/document"}
                    })).await;
                }
            }
        }
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/document"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();
    let navigating = {
        let session = Arc::clone(&session);
        tokio::spawn(async move {
            session
                .navigate(
                    "https://example.test/document",
                    WaitUntil::DomContentLoaded,
                    Duration::from_secs(1),
                )
                .await
        })
    };

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !navigating.is_finished(),
        "DOM event should gate navigation"
    );
    assert_eq!(
        navigating.await.unwrap().unwrap().final_url,
        "https://example.test/document"
    );
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_load_waits_for_event_and_reports_main_document_status_after_redirect() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;

        let event_delay = tokio::time::sleep(Duration::from_millis(80));
        tokio::pin!(event_delay);
        loop {
            tokio::select! {
                _ = &mut event_delay => {
                    send_event(&mut socket, "Network.responseReceived", json!({
                        "type": "Image",
                        "loaderId": "loader-1",
                        "response": {"status": 299}
                    })).await;
                    send_event(&mut socket, "Network.responseReceived", json!({
                        "type": "Document",
                        "loaderId": "stale-loader",
                        "response": {"status": 404}
                    })).await;
                    send_event(&mut socket, "Network.responseReceived", json!({
                        "type": "Document",
                        "loaderId": "loader-1",
                        "response": {"status": 200}
                    })).await;
                    send_event(&mut socket, "Page.frameNavigated", json!({
                        "frame": {
                            "id": "frame-1",
                            "loaderId": "loader-1",
                            "url": "https://redirect.example/start"
                        }
                    })).await;
                    send_event(&mut socket, "Page.frameNavigated", json!({
                        "frame": {
                            "id": "frame-1",
                            "loaderId": "loader-1",
                            "url": "https://final.example/path"
                        }
                    })).await;
                    send_event(&mut socket, "Page.loadEventFired", json!({})).await;
                    break;
                }
                message = socket.next() => {
                    let Message::Text(text) = message.unwrap().unwrap() else {
                        panic!("expected a CDP command");
                    };
                    let command: Value = serde_json::from_str(text.as_str()).unwrap();
                    assert_eq!(command["method"], "Runtime.evaluate");
                    send_response(&mut socket, &command, json!({
                        "result": {"type": "string", "value": "https://final.example/path"}
                    })).await;
                }
            }
        }

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://final.example/path"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();
    let navigating = {
        let session = Arc::clone(&session);
        tokio::spawn(async move {
            session
                .navigate(
                    "https://redirect.example/start",
                    WaitUntil::Load,
                    Duration::from_secs(1),
                )
                .await
        })
    };

    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !navigating.is_finished(),
        "Load must wait for loadEventFired"
    );
    let page = navigating.await.unwrap().unwrap();
    assert_eq!(page.http_status, Some(200));
    assert_eq!(page.final_url, "https://final.example/path");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_load_times_out_when_load_event_never_arrives() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/document"
                }
            }),
        )
        .await;

        let dispose = tokio::time::timeout(
            Duration::from_secs(1),
            next_command(&mut socket, "Target.disposeBrowserContext"),
        )
        .await
        .unwrap();
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();

    assert!(matches!(
        session
            .navigate(
                "https://example.test/document",
                WaitUntil::Load,
                Duration::from_millis(50),
            )
            .await,
        Err(BrowserError::Timeout)
    ));
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_cross_document_navigation_ignores_same_document_events() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        // A pushState from the previous page, delivered while the session is idle.
        send_event(
            &mut socket,
            "Page.navigatedWithinDocument",
            json!({"frameId": "frame-1", "url": "https://example.test/old#a"}),
        )
        .await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.navigatedWithinDocument",
            json!({"frameId": "frame-1", "url": "https://example.test/old#b"}),
        )
        .await;
        assert!(
            tokio::time::timeout(Duration::from_millis(100), socket.next())
                .await
                .is_err(),
            "navigate must keep waiting for the new document"
        );
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/new"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/new"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;

    let page = session
        .navigate(
            "https://example.test/new",
            WaitUntil::Load,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(page.final_url, "https://example.test/new");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_same_document_navigation_does_not_wait_for_load_event() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(&mut socket, &navigate, json!({"frameId": "frame-1"})).await;
        send_event(
            &mut socket,
            "Page.navigatedWithinDocument",
            json!({
                "frameId": "frame-1",
                "url": "https://example.test/#section"
            }),
        )
        .await;

        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({
                "result": {"type": "string", "value": "https://example.test/#section"}
            }),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();

    let page = tokio::time::timeout(
        Duration::from_millis(250),
        session.navigate(
            "https://example.test/#section",
            WaitUntil::Load,
            Duration::from_secs(1),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(page.final_url, "https://example.test/#section");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_blocks_requested_resources_with_one_fetch_handler() {
    let (handled_tx, handled_rx) = tokio::sync::oneshot::channel();
    let (endpoint, server) = fake_browser(move |mut socket| async move {
        create_session(&mut socket).await;
        let enable = next_command(&mut socket, "Fetch.enable").await;
        assert_eq!(
            enable["params"]["patterns"],
            json!([
                {
                    "urlPattern": "*",
                    "resourceType": "Image",
                    "requestStage": "Request"
                },
                {
                    "urlPattern": "*",
                    "resourceType": "Media",
                    "requestStage": "Request"
                },
                {
                    "urlPattern": "*",
                    "resourceType": "Font",
                    "requestStage": "Request"
                }
            ])
        );
        send_response(&mut socket, &enable, json!({})).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Fetch.requestPaused",
            json!({
                "requestId": "request-before-load",
                "resourceType": "Image",
                "request": {"url": "https://example.test/image.png"}
            }),
        )
        .await;
        let fail_request = next_command(&mut socket, "Fetch.failRequest").await;
        assert_eq!(fail_request["params"]["requestId"], "request-before-load");
        assert_eq!(fail_request["params"]["errorReason"], "BlockedByClient");
        send_response(&mut socket, &fail_request, json!({})).await;

        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/page"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;
        let navigate_url = next_command(&mut socket, "Runtime.evaluate").await;
        assert_eq!(navigate_url["params"]["expression"], "location.href");
        send_response(
            &mut socket,
            &navigate_url,
            json!({"result": {"type": "string", "value": "https://example.test/page"}}),
        )
        .await;

        let after_navigation = next_command(&mut socket, "Runtime.evaluate").await;
        assert_eq!(
            after_navigation["params"]["expression"],
            "window.afterNavigate"
        );
        send_response(
            &mut socket,
            &after_navigation,
            json!({"result": {"type": "undefined"}}),
        )
        .await;
        send_event(
            &mut socket,
            "Fetch.requestPaused",
            json!({
                "requestId": "request-after-load",
                "resourceType": "Media",
                "request": {"url": "https://example.test/video.mp4"}
            }),
        )
        .await;
        let fail_request = next_command(&mut socket, "Fetch.failRequest").await;
        assert_eq!(fail_request["params"]["requestId"], "request-after-load");
        send_response(&mut socket, &fail_request, json!({})).await;
        let _ = handled_tx.send(());

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let mut request = request();
    request.block_resources = vec![ResourceKind::Image, ResourceKind::Media, ResourceKind::Font];
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request,
        BrowserCapabilities {
            fetch: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    let page = session
        .navigate(
            "https://example.test/page",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(page.final_url, "https://example.test/page");
    session
        .evaluate_json("window.afterNavigate", false, Duration::from_secs(1))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), handled_rx)
        .await
        .unwrap()
        .unwrap();

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_continues_paused_request_when_fail_request_is_unsupported() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let enable = next_command(&mut socket, "Fetch.enable").await;
        send_response(&mut socket, &enable, json!({})).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Fetch.requestPaused",
            json!({"requestId": "request-1", "resourceType": "Image"}),
        )
        .await;

        let fail_request = next_command(&mut socket, "Fetch.failRequest").await;
        assert_eq!(fail_request["params"]["requestId"], "request-1");
        send_command_error(&mut socket, &fail_request, -32601).await;

        let continue_request = next_command(&mut socket, "Fetch.continueRequest").await;
        assert_eq!(continue_request["params"]["requestId"], "request-1");
        send_response(&mut socket, &continue_request, json!({})).await;

        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/page"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/page"}}),
        )
        .await;

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let mut request = request();
    request.block_resources = vec![ResourceKind::Image];
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request,
        BrowserCapabilities {
            fetch: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    let page = session
        .navigate(
            "https://example.test/page",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(page.final_url, "https://example.test/page");
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_skips_resource_blocking_without_fetch_capability() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/page"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/page"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let mut request = request();
    request.block_resources = vec![ResourceKind::Image];
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request,
        BrowserCapabilities::default(),
    )
    .await
    .unwrap();

    let page = session
        .navigate(
            "https://example.test/page",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(page.final_url, "https://example.test/page");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_skips_resource_blocking_when_fetch_enable_is_unsupported() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let enable = next_command(&mut socket, "Fetch.enable").await;
        send_command_error(&mut socket, &enable, -32601).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/page"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/page"}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let mut request = request();
    request.block_resources = vec![ResourceKind::Font];
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request,
        BrowserCapabilities {
            fetch: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    let page = session
        .navigate(
            "https://example.test/page",
            WaitUntil::Load,
            Duration::from_secs(1),
        )
        .await
        .unwrap();
    assert_eq!(page.final_url, "https://example.test/page");

    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_disposes_context_after_page_driven_navigation() {
    let (endpoint, mut server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let navigate = next_command(&mut socket, "Page.navigate").await;
        send_response(
            &mut socket,
            &navigate,
            json!({"frameId": "frame-1", "loaderId": "loader-1"}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-1",
                    "url": "https://example.test/start"
                }
            }),
        )
        .await;
        send_event(&mut socket, "Page.loadEventFired", json!({})).await;
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "string", "value": "https://example.test/start"}}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "loaderId": "loader-2",
                    "url": "https://outside.test/redirect"
                }
            }),
        )
        .await;
        let dispose = tokio::time::timeout(
            Duration::from_secs(1),
            next_command(&mut socket, "Target.disposeBrowserContext"),
        )
        .await
        .unwrap();
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let mut request = site_auth_request();
    request.block_resources.clear();
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &request,
        BrowserCapabilities::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        session
            .navigate(
                "https://example.test/start",
                WaitUntil::Load,
                Duration::from_secs(1),
            )
            .await
            .unwrap()
            .final_url,
        "https://example.test/start"
    );

    let mut host_violation = session.host_violation.clone();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if host_violation.borrow().is_some() {
                break;
            }
            host_violation
                .changed()
                .await
                .expect("host violation watcher should remain open");
        }
    })
    .await
    .expect("frame navigation event should be processed");
    tokio::time::timeout(Duration::from_secs(1), &mut server)
        .await
        .expect("context should be disposed without another browser command")
        .unwrap();
    assert!(session.closed.load(std::sync::atomic::Ordering::Acquire));
    assert!(matches!(
        session
            .evaluate_json("1 + 1", false, Duration::from_secs(1))
            .await,
        Err(BrowserError::HostNotAllowed(host)) if host == "outside.test"
    ));
}

#[tokio::test]
async fn browser_session_site_auth_closes_after_fetch_blocks_external_document() {
    let (dispose_seen, dispose_seen_rx) = tokio::sync::oneshot::channel();
    let (release_dispose, release_dispose_rx) = tokio::sync::oneshot::channel();
    let (endpoint, server) = fake_browser(move |mut socket| async move {
        create_session(&mut socket).await;
        let enable = next_command(&mut socket, "Fetch.enable").await;
        send_response(&mut socket, &enable, json!({})).await;
        send_event(
            &mut socket,
            "Fetch.requestPaused",
            json!({
                "requestId": "outside-document",
                "request": {"url": "https://outside.test/redirect"},
                "resourceType": "Document"
            }),
        )
        .await;
        let fail = next_command(&mut socket, "Fetch.failRequest").await;
        assert_eq!(fail["params"]["requestId"], "outside-document");
        send_response(&mut socket, &fail, json!({})).await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        dispose_seen.send(()).unwrap();
        release_dispose_rx.await.unwrap();
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &site_auth_request(),
        BrowserCapabilities {
            fetch: true,
            fetch_continue_request: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    dispose_seen_rx.await.unwrap();
    assert!(session.closed.load(std::sync::atomic::Ordering::Acquire));
    assert!(matches!(
        session
            .evaluate_json("1 + 1", false, Duration::from_secs(1))
            .await,
        Err(BrowserError::HostNotAllowed(host)) if host == "outside.test"
    ));
    release_dispose.send(()).unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_ignores_about_blank_and_external_subframe_navigation() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({"frame": {"id": "frame-1", "url": "about:blank"}}),
        )
        .await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "child-frame",
                    "parentId": "frame-1",
                    "url": "https://outside.test/iframe"
                }
            }),
        )
        .await;
        let evaluate = next_command(&mut socket, "Runtime.evaluate").await;
        send_response(
            &mut socket,
            &evaluate,
            json!({"result": {"type": "number", "value": 2}}),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &site_auth_request(),
        BrowserCapabilities::default(),
    )
    .await
    .unwrap();

    let mut events = session.events.lock().await;
    for _ in 0..2 {
        let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.method, "Page.frameNavigated");
        assert!(session.host_violation().is_none());
    }
    drop(events);
    assert_eq!(
        session
            .evaluate_json("1 + 1", false, Duration::from_secs(1))
            .await
            .unwrap(),
        json!(2)
    );
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_rejects_non_network_main_frame_navigation() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        send_event(
            &mut socket,
            "Page.frameNavigated",
            json!({
                "frame": {
                    "id": "frame-1",
                    "url": "file:///etc/passwd"
                }
            }),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &site_auth_request(),
        BrowserCapabilities::default(),
    )
    .await
    .unwrap();

    let mut host_violation = session.host_violation.clone();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if host_violation.borrow().is_some() {
                break;
            }
            host_violation.changed().await.unwrap();
        }
    })
    .await
    .expect("file navigation should be processed as a host violation");
    assert!(matches!(
        session
            .evaluate_json("1 + 1", false, Duration::from_secs(1))
            .await,
        Err(BrowserError::HostNotAllowed(host)) if host == "invalid URL"
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_uses_one_fetch_enable_to_block_hosts_and_resources() {
    let (done, done_rx) = tokio::sync::oneshot::channel();
    let (endpoint, server) = fake_browser(move |mut socket| async move {
        create_session(&mut socket).await;
        let enable = next_command(&mut socket, "Fetch.enable").await;
        assert_eq!(enable["params"]["patterns"].as_array().unwrap().len(), 1);
        assert_eq!(enable["params"]["patterns"][0]["urlPattern"], "*");
        send_response(&mut socket, &enable, json!({})).await;

        for (request_id, url, resource_type, expected_command) in [
            (
                "outside",
                "https://outside.test/pixel",
                "Image",
                "Fetch.failRequest",
            ),
            (
                "allowed",
                "https://example.test/app.js",
                "Script",
                "Fetch.continueRequest",
            ),
            (
                "image",
                "https://example.test/logo.png",
                "Image",
                "Fetch.failRequest",
            ),
        ] {
            send_event(
                &mut socket,
                "Fetch.requestPaused",
                json!({
                    "requestId": request_id,
                    "request": {"url": url},
                    "resourceType": resource_type
                }),
            )
            .await;
            let command = next_command(&mut socket, expected_command).await;
            assert_eq!(command["params"]["requestId"], request_id);
            send_response(&mut socket, &command, json!({})).await;
        }
        done.send(()).unwrap();

        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &site_auth_request(),
        BrowserCapabilities {
            fetch: true,
            fetch_continue_request: true,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();

    done_rx.await.unwrap();
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_without_fetch_continue_only_enables_page_navigation_checks() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let unexpected = tokio::time::timeout(Duration::from_millis(50), async {
            loop {
                let Some(Ok(message)) = socket.next().await else {
                    return None;
                };
                if !matches!(message, Message::Ping(_) | Message::Pong(_)) {
                    return Some(message);
                }
            }
        })
        .await;
        assert!(
            unexpected.is_err(),
            "unexpected command without Fetch support"
        );
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open_with_capabilities(
        Arc::clone(&connection),
        &site_auth_request(),
        BrowserCapabilities {
            fetch: true,
            fetch_continue_request: false,
            ..BrowserCapabilities::default()
        },
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(75)).await;
    session.close().await;
    server.await.unwrap();
}

#[tokio::test]
async fn browser_session_site_auth_warns_once_when_fetch_is_unavailable() {
    let logged = std::sync::atomic::AtomicBool::new(false);
    assert!(super::warn_site_auth_blocking_unavailable_once(&logged));
    assert!(!super::warn_site_auth_blocking_unavailable_once(&logged));
}

#[tokio::test]
async fn browser_session_call_function_errors_and_cookie_debug_redact_values() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;
        let call = next_command(&mut socket, "Runtime.callFunctionOn").await;
        assert_eq!(call["params"]["arguments"][0]["value"], "argument-secret");
        send_response(
            &mut socket,
            &call,
            json!({"exceptionDetails": {"text": "argument-secret return-secret"}}),
        )
        .await;
        let call = next_command(&mut socket, "Runtime.callFunctionOn").await;
        socket
            .send(Message::Text(
                json!({
                    "id": call["id"],
                    "error": {
                        "code": -32000,
                        "message": "argument-secret return-secret"
                    }
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let cookies = next_command(&mut socket, "Network.getCookies").await;
        send_response(
            &mut socket,
            &cookies,
            json!({
                "cookies": [{
                    "name": "session",
                    "value": "cookie-secret",
                    "domain": ".example.test",
                    "path": "/",
                    "expires": 1800000000.0,
                    "secure": true,
                    "httpOnly": true,
                    "sameSite": "Lax"
                }]
            }),
        )
        .await;
        let dispose = next_command(&mut socket, "Target.disposeBrowserContext").await;
        send_response(&mut socket, &dispose, json!({})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());
    let session = CdpBrowserSession::open(Arc::clone(&connection), &request())
        .await
        .unwrap();
    let error = session
        .call_function(
            "function (secret) { throw new Error(secret); }",
            vec![json!("argument-secret")],
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
    let debug = format!("{error:?}");
    assert!(!debug.contains("argument-secret"));
    assert!(!debug.contains("return-secret"));
    assert!(matches!(error, BrowserError::JsException(_)));

    let protocol_error = session
        .call_function(
            "function (secret) { throw new Error(secret); }",
            vec![json!("argument-secret")],
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
    let debug = format!("{protocol_error:?}");
    assert!(!debug.contains("argument-secret"));
    assert!(!debug.contains("return-secret"));

    let cookie = session
        .cookies(&["https://example.test"])
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(cookie.expires, Some(1_800_000_000));
    assert!(cookie.http_only);
    assert_eq!(cookie.same_site, Some(crate::browser::SameSite::Lax));
    assert!(!format!("{cookie:?}").contains("cookie-secret"));
    assert!(format!("{cookie:?}").contains("[REDACTED]"));
    session.close().await;
    server.await.unwrap();
}

#[test]
fn browser_session_resource_blocking_warning_is_logged_once() {
    let logged = std::sync::atomic::AtomicBool::new(false);
    assert!(super::warn_resource_blocking_unavailable_once(&logged));
    assert!(!super::warn_resource_blocking_unavailable_once(&logged));
}

#[test]
fn cookie_params_sends_session_cookie_without_expires() {
    // An engine may read `expires: 0` as the epoch and drop the cookie as already expired.
    let mut cookie = crate::browser::CookieParam {
        name: "sid".into(),
        value: "v".into(),
        domain: ".example.com".into(),
        path: "/".into(),
        secure: true,
        expires: 0.0,
    };
    assert!(super::cookie_params(&cookie).get("expires").is_none());

    cookie.expires = 1_900_000_000.0;
    assert_eq!(
        super::cookie_params(&cookie).get("expires"),
        Some(&json!(1_900_000_000.0))
    );
}
