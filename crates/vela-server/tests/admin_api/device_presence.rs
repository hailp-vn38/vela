use super::*;
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

async fn device_detail(client: &Client, base: &str, token: &str) -> Value {
    client
        .get(format!("{base}/api/admin/devices/presence-device"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn device_list(client: &Client, base: &str, token: &str) -> Value {
    client
        .get(format!("{base}/api/admin/devices?page_size=200"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn device_audit_count(client: &Client, base: &str, token: &str) -> u64 {
    client
        .get(format!(
            "{base}/api/admin/system/audit-logs?resource_type=device&outcome=success"
        ))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["total"]
        .as_u64()
        .unwrap()
}

#[tokio::test]
async fn admin_presence_matches_list_and_detail_and_last_seen_survives_restart() {
    let database = database_url();
    let client = Client::new();
    let (base, task) = server_with_database(true, &database).await;
    let token = admin_web_token(&client, &base).await;

    let agent = client
        .post(format!("{base}/api/admin/agents"))
        .bearer_auth(&token)
        .json(&json!({"key":"presence_agent","name":"Presence agent"}))
        .send()
        .await
        .unwrap();
    assert_eq!(agent.status(), StatusCode::CREATED);
    let created = client
        .post(format!("{base}/api/admin/devices"))
        .bearer_auth(&token)
        .json(&json!({"device_id":"presence-device","agent_key":"presence_agent"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let device_audits_before_presence = device_audit_count(&client, &base, &token).await;
    assert_eq!(device_audits_before_presence, 1);

    let ota = client
        .get(format!("{base}/voice/ota/"))
        .header("Device-Id", "presence-device")
        .header("Client-Id", "presence-client")
        .send()
        .await
        .unwrap();
    assert_eq!(ota.status(), StatusCode::OK);
    let ota: Value = ota.json().await.unwrap();
    let voice_token = ota["websocket"]["token"].as_str().unwrap_or_default();

    let initial_detail = device_detail(&client, &base, &token).await;
    assert_eq!(initial_detail["presence"]["state"], "unknown");
    assert!(
        initial_detail["presence"]["last_seen_at"]
            .as_i64()
            .is_some()
    );
    assert_eq!(initial_detail["ws_online"], false);
    assert_eq!(initial_detail["revision"], 1);
    let initial_list = device_list(&client, &base, &token).await;
    let initial_item = initial_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["device_id"] == "presence-device")
        .unwrap();
    assert_eq!(initial_item["presence"], initial_detail["presence"]);

    let mut request = format!("{base}/voice/v1/")
        .replace("http://", "ws://")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("Protocol-Version", "1".parse().unwrap());
    request
        .headers_mut()
        .insert("Device-Id", "presence-device".parse().unwrap());
    request
        .headers_mut()
        .insert("Client-Id", "presence-client".parse().unwrap());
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

    let mut active_detail = device_detail(&client, &base, &token).await;
    for _ in 0..20 {
        if active_detail["presence"]["state"] == "in_session" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        active_detail = device_detail(&client, &base, &token).await;
    }
    assert_eq!(active_detail["presence"]["state"], "in_session");
    assert_eq!(active_detail["ws_online"], true);
    let active_list = device_list(&client, &base, &token).await;
    let active_item = active_list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["device_id"] == "presence-device")
        .unwrap();
    assert_eq!(active_item["presence"], active_detail["presence"]);

    drop(socket);
    let mut closed_detail = device_detail(&client, &base, &token).await;
    for _ in 0..20 {
        if closed_detail["presence"]["state"] != "in_session" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        closed_detail = device_detail(&client, &base, &token).await;
    }
    // Closing a session extends the liveness window, so the Device still reads as reachable.
    assert_eq!(closed_detail["presence"]["state"], "reachable");
    assert_eq!(closed_detail["ws_online"], false);
    assert_eq!(closed_detail["revision"], 1);
    assert_eq!(
        device_audit_count(&client, &base, &token).await,
        device_audits_before_presence
    );
    let last_seen_before_restart = closed_detail["presence"]["last_seen_at"].as_i64().unwrap();

    task.abort();
    let _ = task.await;
    let (base, task) = server_with_database(true, &database).await;
    let token = admin_web_token(&client, &base).await;
    let restarted_detail = device_detail(&client, &base, &token).await;
    assert_eq!(restarted_detail["presence"]["state"], "unknown");
    assert_eq!(
        restarted_detail["presence"]["last_seen_at"],
        last_seen_before_restart
    );
    task.abort();
}
