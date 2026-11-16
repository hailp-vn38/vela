use super::harness::*;

#[tokio::test]
async fn admin_api_provider_health_is_additive_filterable_and_manual_check_is_authenticated() {
    let (database_uri, key) = seeded_provider(serde_json::json!({
        "name": "Health VAD", "type": "vad", "adapter": "silero_onnx",
        "config_json": {}
    }))
    .await;
    let (base, task) = server_with_extra_config(
        true,
        &database_uri,
        Arc::new(vela_server::database::secrets::EnvSecretResolver),
        r#"
[providers.vad.instances.health_probe]
adapter = "silero_onnx"
"#,
    )
    .await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let providers = format!("{base}/api/admin/providers");

    let unauthenticated = client
        .get(format!("{providers}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);

    let initial = client
        .get(&providers)
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(initial.status(), StatusCode::OK);
    let initial: Value = initial.json().await.unwrap();
    let listed = initial["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|provider| provider["key"] == key)
        .unwrap();
    assert!(listed.get("health").is_some());

    let check = client
        .post(format!("{providers}/{key}/health/check"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(check.status(), StatusCode::OK);
    let checked: Value = check.json().await.unwrap();
    assert_eq!(checked["provider"]["key"], key);
    assert_eq!(checked["status"], "unknown");

    let config_check = client
        .post(format!("{providers}/config:vad:health_probe/health/check"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(config_check.status(), StatusCode::OK);
    let config_checked: Value = config_check.json().await.unwrap();
    assert_eq!(config_checked["provider"]["key"], "health_probe");

    let snapshot = client
        .get(format!("{providers}/health"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(snapshot.status(), StatusCode::OK);
    let snapshot: Value = snapshot.json().await.unwrap();
    assert!(snapshot["entries"].get(&key).is_some());
    assert!(snapshot["entries"].get("config:vad:health_probe").is_some());

    let filtered = client
        .get(format!("{providers}?health=unknown"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(filtered.status(), StatusCode::OK);
    let filtered: Value = filtered.json().await.unwrap();
    let filtered_items = filtered["items"].as_array().unwrap();
    assert_eq!(filtered["total"], filtered_items.len());
    assert!(filtered_items.len() >= 2);
    assert!(filtered_items.iter().any(|item| item["key"] == key));
    assert!(
        filtered_items
            .iter()
            .any(|item| item["key"] == "config:vad:health_probe")
    );
    assert!(
        filtered_items
            .iter()
            .all(|item| item["health"]["status"] == "unknown")
    );

    let invalid_filter = client
        .get(format!("{providers}?health=alive"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_filter.status(), StatusCode::BAD_REQUEST);

    let disabled = client
        .patch(format!("{providers}/{key}"))
        .bearer_auth(&web_token)
        .header("if-match", "\"1\"")
        .json(&serde_json::json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::OK);
    let disabled_check = client
        .post(format!("{providers}/{key}/health/check"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(disabled_check.status(), StatusCode::CONFLICT);

    let missing = client
        .post(format!("{providers}/missing/health/check"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    task.abort();
}

#[tokio::test]
async fn admin_api_provider_and_aggregate_usage_include_diagnostic_traffic_and_reject_non_llm() {
    let (database_uri, key) = seeded_provider(serde_json::json!({
        "name": "Usage LLM", "type": "llm", "adapter": "openai",
        "config_json": {"base_url":"https://example.test/v1","model":"test","max_tokens":8}
    }))
    .await;
    let (base, requests, task) = server_with_loaded_llm(&database_uri, &key).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let providers = format!("{base}/api/admin/providers");

    let diagnostic = client
        .post(format!("{providers}/{key}/test/llm"))
        .bearer_auth(&web_token)
        .json(&serde_json::json!({"input":"usage check"}))
        .send()
        .await
        .unwrap();
    assert_eq!(diagnostic.status(), StatusCode::OK);
    assert_eq!(
        requests.lock().unwrap()[0].usage_source,
        vela_server::providers::llm::UsageSource::Diagnostic
    );

    let usage = client
        .get(format!("{providers}/{key}/usage?range=24h&bucket=hour"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(usage.status(), StatusCode::OK);
    let usage: Value = usage.json().await.unwrap();
    assert_eq!(usage["totals"]["requests"], 1);
    assert_eq!(usage["totals"]["usage_unknown"], 1);
    assert_eq!(usage["by_source"][0]["source"], "diagnostic");

    let summary = client
        .get(format!("{base}/api/admin/llm-usage?range=24h"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(summary.status(), StatusCode::OK);
    let summary: Value = summary.json().await.unwrap();
    let provider = summary["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|provider| provider["provider_key"] == key)
        .unwrap();
    assert_eq!(provider["counts"]["requests"], 1);
    assert_eq!(provider["counts"]["usage_unknown"], 1);

    let invalid_range = client
        .get(format!("{providers}/{key}/usage?range=5m&bucket=hour"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_range.status(), StatusCode::BAD_REQUEST);

    let tts = create_provider(
        &client,
        &providers,
        serde_json::json!({
            "name":"TTS usage rejection", "type":"tts", "adapter":"zerotts_onnx",
            "config_json":{"voice":"maichi","language":"vi-VN"}
        }),
    )
    .await;
    let rejected = client
        .get(format!("{providers}/{tts}/usage?range=24h&bucket=hour"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    task.abort();
}

#[tokio::test]
async fn admin_api_system_live_snapshot_includes_provider_health_without_changing_version() {
    let (base, task) = server(true).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let mut response = client
        .get(format!("{base}/api/admin/system/live"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let chunk = tokio::time::timeout(Duration::from_secs(3), response.chunk())
        .await
        .expect("first System Live SSE event arrives")
        .unwrap()
        .expect("first snapshot chunk");
    let event = String::from_utf8_lossy(&chunk);
    let data = event
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("SSE snapshot data line");
    let snapshot: Value = serde_json::from_str(data).unwrap();
    assert_eq!(snapshot["v"], 1);
    assert!(snapshot.get("provider_health").is_some());
    assert!(snapshot["provider_health"]["entries"].is_object());
    task.abort();
}
