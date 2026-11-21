use super::{AppState, admin_web_token, prepare_device_push, router_with_state};
use crate::lifecycle::RuntimeLifecycle;
use crate::{
    config::AppConfig,
    database::Database,
    providers::ProviderSet,
    services::device::presence::{DevicePresence, SqlitePresenceStore},
    services::device_push::{BrokerEvent, DevicePush, RecordingPublisher},
};
use futures_util::{SinkExt, StreamExt};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

use crate::services::device::presence::tests::ManualClock;

async fn presence_server() -> (
    String,
    Arc<RecordingPublisher>,
    Arc<ManualClock>,
    AppState,
    tokio::task::JoinHandle<()>,
) {
    let directory =
        std::env::temp_dir().join(format!("device-presence-ingest-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let database_path = directory.join("presence.db");
    let config: AppConfig = toml::from_str(&format!(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[database]
url = "sqlite://{}?mode=rwc"
[api]
enabled = true
jwt_secret = "device-presence-test-jwt-signing-secret-0123456789"
[device_push]
enabled = true
endpoint = "broker.example.test:8883"
broker_url = "mqtt://broker.example.test:1883"
broker_username = "vela-server"
broker_password = "device-presence-broker-password"
client_username = "vela-device"
client_password = "device-presence-client-password"
keepalive_seconds = 45
presence_interval_seconds = 60
"#,
        database_path.display()
    ))
    .unwrap();
    let database = Database::connect(&config.database).await.unwrap();
    admin_web_token::seed_default_admin_password(database.pool()).await;
    let clock = Arc::new(ManualClock::new(10_000));
    let mut state = AppState::from_provider_set_with_database_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(database.clone()),
        RuntimeLifecycle::from_config(&config),
    );
    state.device_presence = Arc::new(DevicePresence::new(
        Arc::new(SqlitePresenceStore::new(database)),
        clock.clone(),
        Duration::from_secs(60),
    ));
    let publisher = Arc::new(RecordingPublisher::default());
    state.device_push = Some(Arc::new(
        DevicePush::with_publisher(&config.device_push, publisher.clone()).unwrap(),
    ));
    prepare_device_push(&state).await.unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router_state = state.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, router_with_state(router_state))
            .await
            .unwrap();
    });
    let base = format!("http://{address}");
    (base, publisher, clock, state, server)
}

async fn device_detail(client: &reqwest::Client, base: &str, token: &str) -> Value {
    client
        .get(format!("{base}/api/admin/devices/presence-ingest-device"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[tokio::test]
async fn mqtt_presence_beat_makes_admin_device_reachable() {
    let (base, publisher, clock, state, server) = presence_server().await;
    let client = reqwest::Client::new();
    let token = admin_web_token::admin_web_token(&client, &base).await;

    let agent = client
        .post(format!("{base}/api/admin/agents"))
        .bearer_auth(&token)
        .json(&json!({"key":"presence_ingest_agent","name":"Presence ingest"}))
        .send()
        .await
        .unwrap();
    assert_eq!(agent.status(), StatusCode::CREATED);
    let device = client
        .post(format!("{base}/api/admin/devices"))
        .bearer_auth(&token)
        .json(&json!({"device_id":"presence-ingest-device","agent_key":"presence_ingest_agent"}))
        .send()
        .await
        .unwrap();
    assert_eq!(device.status(), StatusCode::CREATED);
    let web_assistant_candidate = client
        .post(format!("{base}/api/admin/devices"))
        .bearer_auth(&token)
        .json(&json!({
            "device_id":"presence-ingest-web-candidate",
            "agent_key":"presence_ingest_agent"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(web_assistant_candidate.status(), StatusCode::CREATED);

    let ota = client
        .get(format!("{base}/voice/ota/"))
        .header("Device-Id", "presence-ingest-device")
        .header("Client-Id", "presence-ingest-client")
        .send()
        .await
        .unwrap();
    assert_eq!(ota.status(), StatusCode::OK);
    let ota: Value = ota.json().await.unwrap();
    let voice_token = ota["websocket"]["token"].as_str().unwrap_or_default();

    publisher
        .send_broker_event(BrokerEvent::Connected)
        .await
        .unwrap();
    clock.advance(Duration::from_secs(150));
    publisher
        .send_broker_event(BrokerEvent::Publish {
            topic: DevicePush::presence_topic("presence-ingest-device"),
            payload: br#"{"v":1,"type":"beat"}"#.to_vec(),
        })
        .await
        .unwrap();
    publisher
        .send_broker_event(BrokerEvent::Publish {
            topic: DevicePush::presence_topic("presence-ingest-web-candidate"),
            payload: br#"{"v":1,"type":"beat"}"#.to_vec(),
        })
        .await
        .unwrap();

    let detail = device_detail(&client, &base, &token).await;
    assert_eq!(detail["presence"]["state"], "reachable");
    let beat_seen_at = detail["presence"]["last_seen_at"].as_i64().unwrap();
    let web_candidate_detail = client
        .get(format!(
            "{base}/api/admin/devices/presence-ingest-web-candidate"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(web_candidate_detail["presence"]["state"], "reachable");

    clock.advance(Duration::from_secs(1));
    for (topic, payload) in [
        (
            DevicePush::presence_topic("presence-ingest-device"),
            br#"{"v":2,"type":"beat"}"#.to_vec(),
        ),
        (
            DevicePush::presence_topic("presence-ingest-device"),
            br#"{"v":1,"type":"unknown"}"#.to_vec(),
        ),
        (
            DevicePush::presence_topic("presence-ingest-device"),
            br#"{"v":1,"type":"beat","extra":true}"#.to_vec(),
        ),
        (
            DevicePush::presence_topic("presence-ingest-device"),
            b"not-json".to_vec(),
        ),
        (
            "vela/v1/devices/0123456789ABCDEF0123456789ABCDEF/presence".to_owned(),
            br#"{"v":1,"type":"beat"}"#.to_vec(),
        ),
        (
            DevicePush::presence_topic("unknown-presence-device"),
            br#"{"v":1,"type":"beat"}"#.to_vec(),
        ),
    ] {
        publisher
            .send_broker_event(BrokerEvent::Publish { topic, payload })
            .await
            .unwrap();
    }
    let after_invalid = device_detail(&client, &base, &token).await;
    assert_eq!(after_invalid["presence"]["state"], "reachable");
    assert_eq!(after_invalid["presence"]["last_seen_at"], beat_seen_at);

    publisher
        .send_broker_event(BrokerEvent::Publish {
            topic: DevicePush::presence_topic("presence-ingest-device"),
            payload: br#"{"v":1,"type":"paused"}"#.to_vec(),
        })
        .await
        .unwrap();
    let paused = device_detail(&client, &base, &token).await;
    assert_eq!(paused["presence"]["state"], "reachable");
    assert!(paused["presence"]["last_seen_at"].as_i64().unwrap() > beat_seen_at);

    let mut request = format!("{base}/voice/v1/")
        .replace("http://", "ws://")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("Protocol-Version", "1".parse().unwrap());
    request
        .headers_mut()
        .insert("Device-Id", "presence-ingest-device".parse().unwrap());
    request
        .headers_mut()
        .insert("Client-Id", "presence-ingest-client".parse().unwrap());
    if !voice_token.is_empty() {
        request.headers_mut().insert(
            "Authorization",
            format!("Bearer {voice_token}").parse().unwrap(),
        );
    }
    let (mut socket, _) = connect_async(request).await.unwrap();
    socket
        .send(Message::Text(
            json!({
                "type":"hello",
                "version":1,
                "transport":"websocket",
                "audio_params":{"format":"opus","sample_rate":16000,"channels":1,"frame_duration":60}
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let mut active = device_detail(&client, &base, &token).await;
    for _ in 0..20 {
        if active["presence"]["state"] == "in_session" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        active = device_detail(&client, &base, &token).await;
    }
    assert_eq!(active["presence"]["state"], "in_session");
    drop(socket);
    let mut closed = device_detail(&client, &base, &token).await;
    for _ in 0..20 {
        if closed["presence"]["state"] != "in_session" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        closed = device_detail(&client, &base, &token).await;
    }
    assert_eq!(closed["presence"]["state"], "reachable");
    publisher
        .send_broker_event(BrokerEvent::Publish {
            topic: DevicePush::presence_topic("presence-ingest-device"),
            payload: br#"{"v":1,"type":"beat"}"#.to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(
        device_detail(&client, &base, &token).await["presence"]["state"],
        "reachable"
    );

    publisher
        .send_broker_event(BrokerEvent::Disconnected)
        .await
        .unwrap();
    assert_eq!(
        device_detail(&client, &base, &token).await["presence"]["state"],
        "unknown"
    );
    publisher
        .send_broker_event(BrokerEvent::Connected)
        .await
        .unwrap();
    assert_eq!(
        device_detail(&client, &base, &token).await["presence"]["state"],
        "unknown"
    );
    clock.advance(Duration::from_secs(150));
    assert_eq!(
        device_detail(&client, &base, &token).await["presence"]["state"],
        "offline"
    );
    let blocked = client
        .patch(format!("{base}/api/admin/devices/presence-ingest-device"))
        .bearer_auth(&token)
        .header("if-match", "\"1\"")
        .json(&json!({"enabled":false}))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::OK);
    sqlx::query("UPDATE devices SET kind='web_assistant' WHERE device_id=?")
        .bind("presence-ingest-web-candidate")
        .execute(state.database.as_ref().unwrap().pool())
        .await
        .unwrap();

    // Admission and kind changes enter the index at its next refresh (at most 30 seconds).
    tokio::time::sleep(Duration::from_secs(31)).await;
    let blocked_before = device_detail(&client, &base, &token).await;
    let web_candidate_before = client
        .get(format!(
            "{base}/api/admin/devices/presence-ingest-web-candidate"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    for device_id in ["presence-ingest-device", "presence-ingest-web-candidate"] {
        publisher
            .send_broker_event(BrokerEvent::Publish {
                topic: DevicePush::presence_topic(device_id),
                payload: br#"{"v":1,"type":"beat"}"#.to_vec(),
            })
            .await
            .unwrap();
    }
    let blocked_detail = device_detail(&client, &base, &token).await;
    assert_eq!(
        blocked_detail["presence"]["state"],
        blocked_before["presence"]["state"]
    );
    assert_eq!(
        blocked_detail["presence"]["last_seen_at"],
        blocked_before["presence"]["last_seen_at"]
    );
    let web_candidate_after_kind_change = client
        .get(format!(
            "{base}/api/admin/devices/presence-ingest-web-candidate"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        web_candidate_after_kind_change["presence"]["state"],
        web_candidate_before["presence"]["state"]
    );
    assert_eq!(
        web_candidate_after_kind_change["presence"]["last_seen_at"],
        web_candidate_before["presence"]["last_seen_at"]
    );

    state.lifecycle.stopping().cancel();
    server.abort();
    let _ = tokio::time::timeout(Duration::from_secs(1), server).await;
}
