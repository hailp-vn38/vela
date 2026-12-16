use super::super::*;

#[tokio::test]
async fn enabled_gateway_models_are_listed_and_bindable_to_templates() {
    let (base, task) = server(true).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let auth = web_token.as_str();
    let admin = format!("{base}/api/admin");

    for (model_ref, enabled) in [("gm/gemini-4-argon-high", true), ("gm/gemini-off", false)] {
        let status = client
            .post(format!("{admin}/llm-gateway/models"))
            .bearer_auth(auth)
            .json(&serde_json::json!({
                "model_ref": model_ref, "display_name": model_ref, "tags": ["chat"], "enabled": enabled
            }))
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::CREATED);
    }

    let listed: serde_json::Value = client
        .get(format!("{admin}/providers?type=llm"))
        .bearer_auth(auth)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let keys: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["key"].as_str())
        .collect();
    assert!(keys.contains(&"gateway:gm/gemini-4-argon-high"), "{listed}");
    assert!(!keys.contains(&"gateway:gm/gemini-off"), "{listed}");

    assert_eq!(
        client
            .post(format!("{admin}/templates"))
            .bearer_auth(auth)
            .json(&serde_json::json!({"key":"quiet","name":"Quiet","language":"vi-VN","prompt":"Nói ngắn gọn"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        client
            .put(format!("{admin}/templates/quiet/providers/llm"))
            .bearer_auth(auth)
            .header("if-match", "\"1\"")
            .json(&serde_json::json!({"provider_key":"gateway:gm/gemini-4-argon-high"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    task.abort();
}
