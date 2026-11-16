use super::*;

fn push() -> DevicePush {
    let config: DevicePushConfig = toml::from_str(
        "enabled = true\nendpoint = \"h:8883\"\nbroker_url = \"mqtt://b:1883\"\n\
             secret = \"unit-test-secret-0123456789-abcdefghij\"",
    )
    .expect("config parses");
    DevicePush::from_config(&config).expect("enabled")
}

#[test]
fn web_credentials_share_the_device_login_but_get_their_own_client_id() {
    let push = push();
    let device = push
        .credentials_for_ota("web_assistant_1", false)
        .expect("device");
    let tab_a = push
        .web_credentials("web_assistant_1", "aaa")
        .expect("tab a");
    let tab_b = push
        .web_credentials("web_assistant_1", "bbb")
        .expect("tab b");
    assert_eq!(tab_a.username, device.username);
    assert_eq!(tab_a.password, device.password);
    assert_eq!(tab_a.topic, device.topic);
    assert!(device.presence.is_none());
    assert_ne!(tab_a.client_id, tab_b.client_id);
    assert_eq!(tab_a.endpoint, "/mqtt-ws");
    assert!(
        push.authenticate(&tab_a.username, &tab_a.password)
            .is_some()
    );
    assert!(push.web_credentials("vela-server", "aaa").is_none());
}

#[test]
fn service_presence_acl_accepts_uppercase_hex_keys() {
    let push = push();
    assert_eq!(
        push.authorize_topic(
            "vela-server",
            "vela/v1/devices/0123456789ABCDEF0123456789ABCDEF/presence",
            1,
        ),
        Some(BrokerClient::Service)
    );
}
