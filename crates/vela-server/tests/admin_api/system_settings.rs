use super::*;

struct Settings {
    client: Client,
    url: String,
    token: String,
}

impl Settings {
    async fn open(base: &str) -> Self {
        let client = Client::new();
        let token = admin_web_token(&client, base).await;
        Self {
            client,
            url: format!("{base}/api/admin/system/settings"),
            token,
        }
    }

    async fn show(&self) -> Value {
        let response = self
            .client
            .get(&self.url)
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response.json().await.unwrap()
    }

    async fn save(&self, section: &str, revision: i64, body: Value) -> (StatusCode, Value) {
        let response = self
            .client
            .put(format!("{}/{section}", self.url))
            .bearer_auth(&self.token)
            .header("if-match", format!("\"{revision}\""))
            .json(&body)
            .send()
            .await
            .unwrap();
        (response.status(), response.json().await.unwrap())
    }

    async fn v1_status(&self) -> StatusCode {
        let base = self.url.split("/api/").next().unwrap();
        let response = self.client.get(format!("{base}/v1/models")).send();
        response.await.unwrap().status()
    }
}

fn cipher() -> Arc<vela_server::database::credentials::CredentialCipher> {
    Arc::new(vela_server::database::credentials::CredentialCipher::new(1, &[7; 32]).unwrap())
}

fn push_values(enabled: bool) -> Value {
    json!({
        "enabled": enabled, "endpoint": "mqtt.example.test:1883",
        "broker_url": "mqtt://127.0.0.1:1", "broker_username": "vela-server",
        "client_username": "vela-device", "web_endpoint": "/mqtt-ws",
        "keepalive_seconds": 60, "presence_interval_seconds": 60
    })
}

#[tokio::test]
async fn live_sections_apply_at_once_and_stale_or_invalid_saves_change_nothing() {
    let (base, task) = server_with_resolver(true, &database_url(), cipher()).await;
    let settings = Settings::open(&base).await;
    let before = settings.show().await;
    assert_eq!(before["revision"], 1);

    let activate = || async {
        settings
            .client
            .post(format!("{base}/voice/ota/activate"))
            .send()
            .await
            .unwrap()
            .status()
    };
    assert_eq!(activate().await, StatusCode::NOT_FOUND);

    let ota = json!({"values": {"enabled": true, "transport": "ota", "code_ttl_seconds": 600}});
    let (status, saved) = settings.save("device_enrollment", 1, ota.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["settings"]["device_enrollment"], ota["values"]);
    assert_eq!(saved["restart_sections"], json!([]));
    assert_ne!(activate().await, StatusCode::NOT_FOUND);

    let (status, error) = settings.save("device_enrollment", 1, ota).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "revision_conflict");

    let mut speaker = saved["settings"]["speaker"].clone();
    speaker["min_clip_ms"] = json!(1);
    let (status, error) = settings
        .save("speaker", 2, json!({"values": speaker}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["code"], "settings_invalid");
    let (status, _) = settings
        .save("history", 2, json!({"values": {"enabled": true}}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = settings.save("nope", 2, json!({"values": {}})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(settings.show().await, saved);
    task.abort();
}

#[tokio::test]
async fn restart_sections_wait_for_the_next_start_and_passwords_never_come_back() {
    let uri = database_url();
    let (base, task) = server_with_resolver(true, &uri, cipher()).await;
    let settings = Settings::open(&base).await;

    let mut features = settings.show().await["settings"]["features"].clone();
    features["inference_api"] = json!(true);
    let (status, saved) = settings
        .save("features", 1, json!({"values": features}))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["restart_sections"], json!(["features"]));
    assert_eq!(settings.v1_status().await, StatusCode::NOT_FOUND);

    let (status, error) = settings
        .save("device_push", 2, json!({"values": push_values(true)}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "both passwords are needed");
    assert_eq!(error["error"]["code"], "settings_invalid");
    let (status, saved) = settings
        .save(
            "device_push",
            2,
            json!({"values": push_values(true), "broker_password": "broker-secret", "client_password": "client-secret"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["broker_password"]["set"], true);
    assert!(!saved.to_string().contains("-secret"));
    let database = Database::connect(&vela_server::config::DatabaseConfig {
        url: uri.clone(),
        ..Default::default()
    })
    .await
    .unwrap();
    let row: (String, String, String) = sqlx::query_as(
        "SELECT settings_json,broker_credential,client_credential FROM system_settings",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert!(!format!("{row:?}").contains("-secret"));
    task.abort();
    let _ = task.await;

    // The next start runs with the stored sections, passwords included.
    let (base, task) = server_with_resolver(true, &uri, cipher()).await;
    let settings = Settings::open(&base).await;
    let shown = settings.show().await;
    assert_eq!(shown["restart_sections"], json!([]));
    assert_eq!(shown["rejected_sections"], json!([]));
    assert_eq!(settings.v1_status().await, StatusCode::UNAUTHORIZED);
    // An edit that leaves the passwords out keeps them.
    let (status, saved) = settings
        .save("device_push", 3, json!({"values": push_values(false)}))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["client_password"]["set"], true);
    assert_eq!(saved["restart_sections"], json!(["device_push"]));
    task.abort();
    let _ = task.await;

    // A stored section that cannot run does not stop startup: the web must stay reachable.
    sqlx::query("UPDATE system_settings SET settings_json=json_set(settings_json,'$.browser',json('{\"crawl\":\"bad\"}'))")
        .execute(database.pool())
        .await
        .unwrap();
    let (base, task) = server_with_resolver(true, &uri, cipher()).await;
    let shown = Settings::open(&base).await.show().await;
    assert_eq!(shown["rejected_sections"], json!(["browser"]));
    assert_eq!(shown["settings"]["browser"]["crawl"], "bad");
    task.abort();
}

/// Saving checks what it can; the files behind a section can still be gone at the next start.
#[tokio::test]
async fn a_stored_section_that_fails_to_start_leaves_the_web_reachable() {
    let uri = database_url();
    let missing = std::env::temp_dir().join(format!("vela-settings-{}", uuid::Uuid::new_v4()));
    std::fs::write(&missing, "a file, so nothing can be created below it").unwrap();
    let extra = format!(
        "[database.devices.enrollment]\nprompt_assets_dir = \"{0}/prompts\"\n[wiki]\nvault_dir = \"{0}/vault\"\n",
        missing.display()
    );
    let (base, task) = server_with_extra_config(true, &uri, cipher(), &extra).await;
    let settings = Settings::open(&base).await;
    let mut features = settings.show().await["settings"]["features"].clone();
    features["orchestrator"] = json!(true);
    features["inference_api"] = json!(true);
    let (status, saved) = settings
        .save("features", 1, json!({"values": features}))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    task.abort();
    let _ = task.await;
    let database = Database::connect(&vela_server::config::DatabaseConfig {
        url: uri.clone(),
        ..Default::default()
    })
    .await
    .unwrap();
    sqlx::query("UPDATE system_settings SET settings_json=json_set(settings_json,'$.device_enrollment',json('{\"enabled\":true,\"transport\":\"websocket\",\"code_ttl_seconds\":600}'))")
        .execute(database.pool())
        .await
        .unwrap();

    let (base, task) = server_with_extra_config(true, &uri, cipher(), &extra).await;
    let settings = Settings::open(&base).await;
    let shown = settings.show().await;
    assert_eq!(
        shown["rejected_sections"],
        json!(["device_enrollment", "features"])
    );
    assert_eq!(shown["restart_sections"], json!([]));
    assert_eq!(shown["settings"]["features"]["orchestrator"], true);
    // Only the background agents are off; the rest of the section runs.
    assert_eq!(settings.v1_status().await, StatusCode::UNAUTHORIZED);

    // A corrected section is no longer reported, live or not.
    let ota = json!({"values": {"enabled": true, "transport": "ota", "code_ttl_seconds": 600}});
    let (status, saved) = settings.save("device_enrollment", 2, ota).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["rejected_sections"], json!(["features"]));
    let mut features = shown["settings"]["features"].clone();
    features["vision"] = json!(true);
    let (status, saved) = settings
        .save("features", 3, json!({"values": features}))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["rejected_sections"], json!([]));
    assert_eq!(saved["restart_sections"], json!(["features"]));
    // The server runs without the agents, so turning them off leaves nothing to restart for.
    features["vision"] = json!(false);
    features["orchestrator"] = json!(false);
    let (_, saved) = settings
        .save("features", 4, json!({"values": features}))
        .await;
    assert_eq!(saved["restart_sections"], json!([]), "{saved}");
    task.abort();
    let _ = std::fs::remove_file(missing);
}
