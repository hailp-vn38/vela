use super::*;

/// A Reminder owned by the Web Assistant Device is spoken into the session the Floating Chat opens
/// on a Wake Signal (hello `reminders`), and completes on that session's Playback ACK.
#[tokio::test]
async fn due_reminder_is_spoken_into_an_opted_in_web_assistant_session() {
    let providers = Arc::new(ProviderSet::with_all(
        Arc::new(VoiceVad),
        Arc::new(VoiceAsr),
        Arc::new(VoiceLlm),
        Arc::new(VoiceTts),
    ));
    let (base, task, database_url) = start_with_database(providers, "physical-token", false).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let auth = web_token.as_str();
    client
        .post(format!("{base}/api/admin/agents"))
        .bearer_auth(auth)
        .json(&serde_json::json!({"key":"studio","name":"Studio"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let settings = client
        .put(format!("{base}/api/admin/system/assistant-device"))
        .bearer_auth(auth)
        .json(&serde_json::json!({"agent_key":"studio","enabled":true}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<serde_json::Value>()
        .await
        .unwrap();
    let identity = settings["device_id"].as_str().unwrap();
    // Only the assistant's own voice session may target the Web Assistant Device, so the row is
    // created the way its reminder tool does rather than through the Admin API.
    let database = vela_server::database::Database::connect(&vela_server::config::DatabaseConfig {
        url: database_url,
        ..Default::default()
    })
    .await
    .unwrap();
    let audit = uuid::Uuid::new_v4().to_string();
    let (reminder, _) = vela_server::database::notifications::DeviceNotifications::new(database)
        .create_with_context(
            identity,
            &vela_server::database::notifications::MutationContext {
                caller: "web-assistant-test",
                request_id: "web-reminder",
                audit_request_id: &audit,
                source: vela_server::database::notifications::ReminderSource::WebAssistant,
                agent_scope: None,
            },
            vela_server::database::notifications::CreateReminder {
                message: "Uống nước".into(),
                delay_seconds: Some(1),
                scheduled_at: None,
                timezone: None,
            },
        )
        .await
        .unwrap();
    // Due before the session opens: the session's registration is what wakes the scheduler.
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let ticket = client
        .post(format!("{base}/api/admin/assistant/ws-ticket"))
        .bearer_auth(auth)
        .header("Origin", "http://localhost")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<serde_json::Value>()
        .await
        .unwrap();
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!(
        "{}/voice/v1/?device-id={identity}&client-id={}&ticket={}",
        base.replacen("http", "ws", 1),
        ticket["client_id"].as_str().unwrap(),
        ticket["ticket"].as_str().unwrap()
    )
    .into_client_request()
    .unwrap();
    request
        .headers_mut()
        .insert("Origin", "http://localhost".parse().unwrap());
    let mut socket = tokio_tungstenite::connect_async(request).await.unwrap().0;
    send(
        &mut socket,
        serde_json::json!({"type":"hello","features":{"turn_status":true,"mcp":false,"reminders":true}}),
    )
    .await;
    assert_eq!(next_json(&mut socket).await["type"], "hello");

    let mut audio = 0;
    let mut attempt = None;
    let mut spoken = String::new();
    let outcome = loop {
        let message = tokio::time::timeout(Duration::from_secs(8), socket.next())
            .await
            .expect("reminder is delivered to the web session")
            .unwrap()
            .unwrap();
        if message.is_binary() {
            audio += 1;
            continue;
        }
        let event: serde_json::Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        match (event["type"].as_str(), event["state"].as_str()) {
            (Some("tts"), Some("start")) => {
                assert_eq!(event["source"], "reminder");
                assert_eq!(event["reminder_id"], reminder.id.as_str());
                attempt = event["attempt_id"].as_str().map(str::to_owned);
            }
            (Some("tts"), Some("sentence_start")) => {
                assert!(event.get("source").is_none());
                assert!(event.get("request_id").is_none());
                assert!(event.get("reminder_id").is_none());
                assert!(event.get("attempt_id").is_none());
                spoken.push_str(event["text"].as_str().unwrap());
            }
            (Some("tts"), Some("result")) => {
                assert_eq!(event["outcome"], "completed");
                send(
                    &mut socket,
                    serde_json::json!({
                        "type":"reminder","event":"played","session_id":event["session_id"],
                        "reminder_id":reminder.id,"attempt_id":attempt.clone().unwrap(),
                    }),
                )
                .await;
            }
            (Some("reminder"), _) if event["event"] == "delivery_result" => {
                break event["outcome"].clone();
            }
            _ => {}
        }
    };
    assert_eq!(outcome, "completed");
    assert_eq!(spoken, "Uống nước");
    assert!(audio > 0);
    task.abort();
}
