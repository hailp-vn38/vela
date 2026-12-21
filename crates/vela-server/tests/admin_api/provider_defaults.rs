use super::super::*;

async fn create_edge_tts(client: &Client, base: &str, token: &str) -> String {
    let created = client
        .post(format!("{base}/api/admin/providers"))
        .bearer_auth(token)
        .json(&json!({"name": "Edge", "type": "tts", "adapter": "edge_tts", "config_json": {}}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    created.json::<Value>().await.unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn tts_default(client: &Client, base: &str, token: &str) -> Value {
    let listed = client
        .get(format!("{base}/api/admin/provider-defaults"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = listed.json::<Value>().await.unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 4);
    listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == "tts")
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_server_default_is_chosen_on_the_web_and_protects_its_provider() {
    let (base, task) = server(true).await;
    let client = Client::new();
    let token = admin_web_token(&client, &base).await;
    let key = create_edge_tts(&client, &base, &token).await;
    let url = format!("{base}/api/admin/provider-defaults/tts");

    assert!(tts_default(&client, &base, &token).await["provider_key"].is_null());

    let wrong_type = client
        .put(format!("{base}/api/admin/provider-defaults/asr"))
        .bearer_auth(&token)
        .json(&json!({"provider_key": key}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_type.status(), StatusCode::BAD_REQUEST);

    let set = client
        .put(&url)
        .bearer_auth(&token)
        .json(&json!({"provider_key": key}))
        .send()
        .await
        .unwrap();
    assert_eq!(set.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        tts_default(&client, &base, &token).await["provider_key"],
        key
    );

    let disabled = client
        .patch(format!("{base}/api/admin/providers/{key}"))
        .bearer_auth(&token)
        .header("if-match", "\"1\"")
        .json(&json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::CONFLICT);
    assert_eq!(
        disabled.json::<Value>().await.unwrap()["error"]["code"],
        "provider_is_default"
    );

    let deleted = client
        .delete(format!("{base}/api/admin/providers/{key}"))
        .bearer_auth(&token)
        .header("if-match", "\"1\"")
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::CONFLICT);

    let cleared = client
        .delete(&url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(cleared.status(), StatusCode::NO_CONTENT);
    assert!(tts_default(&client, &base, &token).await["provider_key"].is_null());

    let unknown_type = client
        .put(format!("{base}/api/admin/provider-defaults/speaker"))
        .bearer_auth(&token)
        .json(&json!({"provider_key": key}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_type.status(), StatusCode::NOT_FOUND);
    task.abort();
}
