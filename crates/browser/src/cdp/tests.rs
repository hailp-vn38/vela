use std::{future::Future, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::{
    WebSocketStream, accept_async, accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
    },
};

use super::{CdpConnection, CdpError};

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
        let socket = accept_async(stream).await.unwrap();
        handler(socket).await;
    });
    (format!("ws://{addr}/devtools/browser/test"), task)
}

async fn next_command(socket: &mut TestSocket) -> Value {
    let message = socket.next().await.unwrap().unwrap();
    let Message::Text(text) = message else {
        panic!("expected a CDP command");
    };
    serde_json::from_str(text.as_str()).unwrap()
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

async fn send_event(socket: &mut TestSocket, session_id: &str, method: &str) {
    socket
        .send(Message::Text(
            json!({"sessionId": session_id, "method": method, "params": {}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
}

#[tokio::test]
async fn browser_cdp_matches_responses_even_when_they_arrive_out_of_order() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let first = next_command(&mut socket).await;
        let second = next_command(&mut socket).await;
        send_response(&mut socket, &second, json!({"answer": "second"})).await;
        send_response(&mut socket, &first, json!({"answer": "first"})).await;
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());

    let (first, second) = tokio::join!(
        connection.send("Test.first", json!({}), Duration::from_secs(1)),
        connection.send("Test.second", json!({}), Duration::from_secs(1)),
    );

    assert_eq!(first.unwrap(), json!({"answer": "first"}));
    assert_eq!(second.unwrap(), json!({"answer": "second"}));
    server.await.unwrap();
}

#[tokio::test]
#[allow(clippy::result_large_err)]
async fn browser_cdp_sets_the_requested_host_header() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let socket = accept_hdr_async(stream, |request: &Request, response: Response| {
            assert_eq!(request.headers().get("host").unwrap(), "localhost");
            Ok(response)
        })
        .await
        .unwrap();
        drop(socket);
    });
    let endpoint = format!("ws://{addr}/devtools/browser/test");

    let connection = CdpConnection::connect(&endpoint, Some("localhost"))
        .await
        .unwrap();

    drop(connection);
    server.await.unwrap();
}

#[tokio::test]
async fn browser_cdp_times_out_commands_without_a_response() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let _command = next_command(&mut socket).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    })
    .await;
    let connection = CdpConnection::connect(&endpoint, None).await.unwrap();

    let result = connection
        .send("Test.neverReplies", json!({}), Duration::from_millis(10))
        .await;

    assert!(matches!(result, Err(CdpError::Timeout)));
    server.await.unwrap();
}

#[tokio::test]
async fn browser_cdp_fails_all_pending_commands_when_the_socket_closes() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let _first = next_command(&mut socket).await;
        let _second = next_command(&mut socket).await;
        socket.close(None).await.unwrap();
    })
    .await;
    let connection = Arc::new(CdpConnection::connect(&endpoint, None).await.unwrap());

    let (first, second) = tokio::join!(
        connection.send("Test.first", json!({}), Duration::from_secs(1)),
        connection.send("Test.second", json!({}), Duration::from_secs(1)),
    );

    assert!(matches!(first, Err(CdpError::Disconnected)));
    assert!(matches!(second, Err(CdpError::Disconnected)));
    server.await.unwrap();
}

#[tokio::test]
async fn browser_cdp_routes_events_to_the_matching_session() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let ready = next_command(&mut socket).await;
        send_response(&mut socket, &ready, json!({})).await;
        send_event(&mut socket, "target-b", "Page.loadEventFired").await;
        send_event(&mut socket, "target-a", "Page.domContentEventFired").await;
    })
    .await;
    let connection = CdpConnection::connect(&endpoint, None).await.unwrap();
    let target_a = connection.subscribe_events("target-a");
    let target_b = connection.subscribe_events("target-b");
    connection
        .send("Test.ready", json!({}), Duration::from_secs(1))
        .await
        .unwrap();

    let event_a = tokio::time::timeout(Duration::from_secs(1), target_a.recv())
        .await
        .unwrap()
        .unwrap();
    let event_b = tokio::time::timeout(Duration::from_secs(1), target_b.recv())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(event_a.method, "Page.domContentEventFired");
    assert_eq!(event_b.method, "Page.loadEventFired");
    server.await.unwrap();
}

#[tokio::test]
async fn browser_cdp_event_queue_drops_oldest_and_counts_dropped_events() {
    let (endpoint, server) = fake_browser(|mut socket| async move {
        let ready = next_command(&mut socket).await;
        send_response(&mut socket, &ready, json!({})).await;
        send_event(&mut socket, "target", "Page.eventOne").await;
        send_event(&mut socket, "target", "Page.eventTwo").await;
        send_event(&mut socket, "target", "Page.eventThree").await;
    })
    .await;
    let connection = CdpConnection::connect(&endpoint, None).await.unwrap();
    let events = connection.subscribe_events_with_capacity("target", 2);
    connection
        .send("Test.ready", json!({}), Duration::from_secs(1))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while events.dropped_events() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let first_retained = events.recv().await.unwrap();
    let second_retained = events.recv().await.unwrap();

    assert_eq!(events.dropped_events(), 1);
    assert_eq!(first_retained.method, "Page.eventTwo");
    assert_eq!(second_retained.method, "Page.eventThree");
    server.await.unwrap();
}

#[test]
fn browser_cdp_event_debug_redacts_parameter_values() {
    let event = super::CdpEvent {
        method: "Network.requestWillBeSentExtraInfo".into(),
        params: json!({"headers": {"Cookie": "session=secret-cookie"}}),
    };

    let debug = format!("{event:?}");

    assert!(debug.contains("Network.requestWillBeSentExtraInfo"));
    assert!(debug.contains("[REDACTED]"));
    assert!(!debug.contains("secret-cookie"));
}
