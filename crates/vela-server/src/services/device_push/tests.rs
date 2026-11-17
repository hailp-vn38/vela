use super::*;

fn push() -> DevicePush {
    let config: DevicePushConfig = toml::from_str(
        "enabled = true\nendpoint = \"h:8883\"\nbroker_url = \"mqtt://b:1883\"\n\
             broker_username = \"vela-server\"\nbroker_password = \"broker-password\"\n\
             client_username = \"vela-device\"\nclient_password = \"client-password\"\n\
             web_endpoint = \"wss://broker.example.test:8884/mqtt\"",
    )
    .expect("config parses");
    DevicePush::from_config(&config).expect("enabled")
}

#[test]
fn ota_and_web_credentials_use_configured_client_login_and_endpoints() {
    let push = push();
    let device = push
        .credentials_for_ota("web_assistant_1", true)
        .expect("device");
    let tab_a = push
        .web_credentials("web_assistant_1", "aaa")
        .expect("tab a");
    let tab_b = push
        .web_credentials("web_assistant_1", "bbb")
        .expect("tab b");

    assert_eq!(device.username, "vela-device");
    assert_eq!(device.password, "client-password");
    assert_eq!(device.endpoint, "h:8883");
    assert_eq!(tab_a.username, "vela-device");
    assert_eq!(tab_a.password, "client-password");
    assert_eq!(tab_a.endpoint, "wss://broker.example.test:8884/mqtt");
    assert_eq!(tab_a.topic, device.topic);
    assert_eq!(tab_a.client_id, "vela-web-aaa");
    assert_eq!(
        device.client_id,
        format!(
            "vela-{}",
            &hex(&sha2::Sha256::digest(b"web_assistant_1"))[..32]
        )
    );
    assert!(device.presence.is_some());
    assert!(tab_a.presence.is_none());
    assert_ne!(tab_a.client_id, tab_b.client_id);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
