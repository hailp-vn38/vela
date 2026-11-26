use super::validate_config;

#[test]
fn legacy_browser_fields_are_read_but_omitted_when_written() {
    let legacy = serde_json::json!({
        "gateway_binding": "pool:muse",
        "model": "muse-chat",
        "cdp_port": 1,
        "headless": false,
    });

    let written = validate_config(&legacy).expect("legacy config should remain valid");
    let written: serde_json::Value = serde_json::from_str(&written).unwrap();

    assert!(written.get("cdp_port").is_none());
    assert!(written.get("headless").is_none());
}
