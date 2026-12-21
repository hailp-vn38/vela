use super::super::*;

/// A server whose Model Packages live in an empty directory, so nothing is downloaded.
async fn server_without_models() -> (String, tokio::task::JoinHandle<()>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let (base, task) = server_with_model_inventory(
        true,
        &database_url(),
        Arc::new(vela_server::database::secrets::EnvSecretResolver),
        "",
        ModelInventory::Directory(root.path().to_path_buf()),
    )
    .await;
    (base, task, root)
}

#[tokio::test]
async fn a_local_provider_cannot_be_created_before_its_model_is_downloaded() {
    let (base, task, _root) = server_without_models().await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;

    let models = client
        .get(format!("{base}/api/admin/models"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(models.status(), StatusCode::OK);
    let models = models.json::<Value>().await.unwrap();
    let silero = models["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["adapter"] == "silero_onnx")
        .unwrap();
    assert_eq!(silero["state"], "not_installed");

    let adapters = client
        .get(format!("{base}/api/admin/provider-adapters?type=vad"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let silero_adapter = adapters["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["adapter"] == "silero_onnx")
        .unwrap();
    assert_eq!(silero_adapter["model_installed"], false);

    let created = client
        .post(format!("{base}/api/admin/providers"))
        .bearer_auth(&web_token)
        .json(&json!({
            "name": "Silero",
            "type": "vad",
            "adapter": "silero_onnx",
            "config_json": {},
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CONFLICT);
    assert_eq!(
        created.json::<Value>().await.unwrap()["error"]["code"],
        "model_not_installed"
    );

    let remote = client
        .post(format!("{base}/api/admin/providers"))
        .bearer_auth(&web_token)
        .json(&json!({
            "name": "Edge",
            "type": "tts",
            "adapter": "edge_tts",
            "config_json": {"voice": "ja-JP-NanamiNeural", "language": "ja-JP"},
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        remote.status(),
        StatusCode::CREATED,
        "remote adapters need no model"
    );
    task.abort();
}

#[tokio::test]
async fn unknown_models_are_not_found_and_a_used_model_cannot_be_removed() {
    let (base, task) = server(true).await;
    let client = Client::new();
    let web_token = admin_web_token(&client, &base).await;

    let unknown = client
        .post(format!("{base}/api/admin/models/edge_tts/download"))
        .bearer_auth(&web_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let providers = format!("{base}/api/admin/providers");
    let key = create_provider(
        &client,
        &providers,
        json!({"name": "Silero", "type": "vad", "adapter": "silero_onnx", "config_json": {}}),
    )
    .await;

    let removed = client
        .delete(format!("{base}/api/admin/models/silero_onnx"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::CONFLICT);
    assert_eq!(
        removed.json::<Value>().await.unwrap()["error"]["code"],
        "model_in_use"
    );

    let models = client
        .get(format!("{base}/api/admin/models"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let silero = models["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["adapter"] == "silero_onnx")
        .unwrap()
        .clone();
    assert_eq!(silero["state"], "installed");
    assert!(
        silero["used_by"].as_array().unwrap().contains(&json!(key)),
        "{silero}"
    );
    task.abort();
}
