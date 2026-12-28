use super::FirmwareReport;
use serde_json::json;

fn esp32(partitions: serde_json::Value) -> serde_json::Value {
    json!({
        "application": { "name": "app", "version": "2.5.2", "elf_sha256": "ab" },
        "board": { "type": "bread-compact-wifi", "name": "bread-compact-wifi-128x64" },
        "partition_table": partitions
    })
}

#[test]
fn an_esp32_updates_only_with_two_app_slots() {
    let two = FirmwareReport::parse(&esp32(json!([
        { "label": "nvs", "type": 1, "subtype": 2, "size": 16384 },
        { "label": "ota_0", "type": 0, "subtype": 16, "size": 4128768 },
        { "label": "ota_1", "type": 0, "subtype": 17, "size": 4000000 }
    ])))
    .unwrap();
    assert!(two.updatable);
    assert_eq!(two.slot_size, Some(4_000_000));
    assert_eq!(two.build_id.as_deref(), Some("ab"));
    assert_eq!(two.poll_seconds, None);

    let one = FirmwareReport::parse(&esp32(json!([
        { "label": "factory", "type": 0, "subtype": 0, "size": 3080192 }
    ])))
    .unwrap();
    assert!(!one.updatable);
}

#[test]
fn a_panel_updates_once_it_runs_from_a_package() {
    let mut body = json!({
        "application": { "version": "0.1.0" },
        "board": { "type": "luckfox-86-panel", "name": "luckfox-86-panel-1408" }
    });
    assert!(!FirmwareReport::parse(&body).unwrap().updatable);
    body["application"]["build_id"] = json!("cd");
    body["update"] = json!({ "poll_seconds": 900, "build_id": "ef" });
    let report = FirmwareReport::parse(&body).unwrap();
    assert!(report.updatable);
    assert_eq!(report.poll_seconds, Some(900));
    assert_eq!(report.updating.as_deref(), Some("ef"));
}

#[test]
fn a_client_without_a_version_reports_nothing() {
    assert_eq!(FirmwareReport::parse(&json!({})), None);
}
