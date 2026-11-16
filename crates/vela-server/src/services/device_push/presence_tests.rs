use super::device_key_from_presence_topic;

#[test]
fn presence_topic_requires_exact_lowercase_device_key_shape() {
    assert_eq!(
        device_key_from_presence_topic("vela/v1/devices/0123456789abcdef0123456789abcdef/presence"),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert!(
        device_key_from_presence_topic("vela/v1/devices/0123456789ABCDEF0123456789ABCDEF/presence")
            .is_none()
    );
    assert!(
        device_key_from_presence_topic(
            "vela/v1/devices/0123456789abcdef0123456789abcdef/extra/presence"
        )
        .is_none()
    );
}
