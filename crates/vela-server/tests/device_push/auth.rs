use crate::harness::{push_config, start};

#[tokio::test]
async fn mqtt_auth_routes_are_removed_when_device_push_is_enabled() {
    let (base, _db, task) = start(push_config(), false).await;
    let response = reqwest::Client::new()
        .post(format!("{base}/mqtt/auth/user"))
        .json(&serde_json::json!({
            "username": "vela-device",
            "password": "client-password",
            "clientid": "c"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
    task.abort();
}
