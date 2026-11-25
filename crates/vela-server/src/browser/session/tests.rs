use std::{future::Future, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

use super::CdpBrowserSession;
use crate::browser::{BrowserRole, BrowserSession, CdpConnection, SessionRequest, WaitUntil};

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

fn request() -> SessionRequest {
    SessionRequest {
        role: BrowserRole::Trusted,
        cookies: Vec::new(),
        block_resources: Vec::new(),
        allowed_hosts: Vec::new(),
    }
}

#[tokio::test]
async fn browser_session_uses_one_flattened_target_and_disposes_its_context_once() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        create_session(&mut socket).await;

        let navigate = next_command(&mut socket, "Page.navigate").await;
        assert_eq!(navigate["sessionId"], "session-1");
        assert_eq!(navigate["params"]["url"], "https://example.test/start");
        send_response(&mut socket, &navigate, json!({"loaderId": "loader-1"})).await;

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
