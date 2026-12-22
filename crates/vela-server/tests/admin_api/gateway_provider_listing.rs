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

#[tokio::test]
async fn a_gateway_model_has_a_read_only_provider_detail() {
    let (base, task) = server(true).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;
    let auth = web_token.as_str();
    let admin = format!("{base}/api/admin");
    let get = |path: String| {
        let request = client.get(format!("{admin}{path}")).bearer_auth(auth);
        async move {
            let response = request.send().await.unwrap();
            let status = response.status();
            let body: serde_json::Value = response.json().await.unwrap();
            (status, body)
        }
    };

    for (model_ref, enabled) in [("gm/gemini-4-argon-high", true), ("gm/gemini-off", false)] {
        let status = client
            .post(format!("{admin}/llm-gateway/models"))
            .bearer_auth(auth)
            .json(&serde_json::json!({
                "model_ref": model_ref, "display_name": model_ref,
                "tags": ["chat", "vision"], "enabled": enabled
            }))
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::CREATED);
    }
    let status = client
        .post(format!("{admin}/templates"))
        .bearer_auth(auth)
        .json(&serde_json::json!({"key":"quiet","name":"Quiet","language":"vi-VN","prompt":"Nói ngắn gọn"}))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::CREATED);
    let status = client
        .put(format!("{admin}/templates/quiet/providers/llm"))
        .bearer_auth(auth)
        .header("if-match", "\"1\"")
        .json(&serde_json::json!({"provider_key":"gateway:gm/gemini-4-argon-high"}))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::OK);

    let provider = "/providers/gateway%3Agm%2Fgemini-4-argon-high";
    let (status, detail) = get(provider.to_owned()).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["key"], "gateway:gm/gemini-4-argon-high");
    assert_eq!(detail["source"], "gateway");
    assert_eq!(detail["enabled"], 1);
    let config: serde_json::Value =
        serde_json::from_str(detail["config_json"].as_str().unwrap()).unwrap();
    assert_eq!(
        config,
        serde_json::json!({"model": "gemini-4-argon-high", "tags": ["chat", "vision"]})
    );

    // The list and the detail describe the same model.
    let (_, listed) = get("/providers?type=llm".to_owned()).await;
    let item = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["key"] == detail["key"])
        .unwrap();
    assert_eq!(item["config_json"], detail["config_json"]);
    assert_eq!(item["revision"], detail["revision"]);

    let (status, templates) = get(format!("{provider}/templates")).await;
    assert_eq!(status, StatusCode::OK, "{templates}");
    assert_eq!(templates["total"], 1);
    assert_eq!(templates["items"][0]["key"], "quiet");

    let (status, usage) = get(format!("{provider}/usage?range=24h")).await;
    assert_eq!(status, StatusCode::OK, "{usage}");

    let check = client
        .post(format!("{admin}{provider}/health/check"))
        .bearer_auth(auth)
        .send()
        .await
        .unwrap();
    assert_eq!(check.status(), StatusCode::OK);

    let (status, off) = get("/providers/gateway%3Agm%2Fgemini-off".to_owned()).await;
    assert_eq!(status, StatusCode::OK, "{off}");
    assert_eq!(off["enabled"], 0);
    let (status, _) = get("/providers/gateway%3Agm%2Fmissing".to_owned()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    task.abort();
}
