use super::*;
use serde_json::json;

fn config() -> AppConfig {
    toml::from_str("[server]\nbind = \"127.0.0.1:0\"\npublic_ws_url = \"ws://127.0.0.1:0/\"\n")
        .unwrap()
}

#[test]
fn every_section_reads_back_what_it_applied() {
    let changed = json!({
        "conversation": {"max_history_messages": 20, "max_tool_result_chars": 4096, "max_calls_per_round": 3, "max_rounds_per_turn": 2, "tool_execution_budget_ms": 5000, "result_delivery": "direct_tts", "tool_policy": [{"name": "x", "result_delivery": "silent"}]},
        "speaker": {"similarity_threshold": 0.75, "min_clip_ms": 3000, "max_clip_ms": 9000, "min_speech_ms": 1500},
        "device_enrollment": {"enabled": true, "transport": "ota", "code_ttl_seconds": 300},
        "device_push": {"enabled": true, "endpoint": "a:1", "broker_url": "mqtt://b:1", "broker_username": "b", "client_username": "c", "web_endpoint": "/x", "keepalive_seconds": 30, "presence_interval_seconds": 20},
        "browser": {"crawl": "http://a:1", "site_auth": "http://a:2", "news": "http://a:3"},
        "history": {"enabled": true, "retention_days": 7},
        "features": {"inference_api": true, "vision": true, "system_mcp": true, "memory": true, "wiki": true, "orchestrator": true}
    });
    let settings: SystemSettings = serde_json::from_value(changed.clone()).unwrap();
    let mut target = config();
    let defaults = SystemSettings::from_config(&target);
    for section in Section::ALL {
        assert_ne!(defaults.section(section), changed[section.key()]);
        settings.apply(section, &mut target);
    }
    assert_eq!(SystemSettings::from_config(&target), settings);
}

#[test]
fn a_stored_section_survives_field_changes_but_a_saved_one_must_be_exact() {
    let defaults = SystemSettings::from_config(&config());
    let partial = json!({"enabled": true, "gone": 1});
    let history = defaults
        .with_stored_section(Section::History, &partial)
        .unwrap()
        .history;
    assert_eq!((history.enabled, history.retention_days), (true, 30));
    assert!(defaults.with_section(Section::History, partial).is_none());
}

#[test]
fn a_section_the_deployment_cannot_run_is_refused() {
    let defaults = SystemSettings::from_config(&config());
    for (section, field, value) in [
        (Section::Conversation, "max_history_messages", json!(0)),
        (Section::Speaker, "similarity_threshold", json!(1.5)),
        (Section::DeviceEnrollment, "code_ttl_seconds", json!(5)),
        // Needs api.enabled, which this config leaves off.
        (Section::DeviceEnrollment, "enabled", json!(true)),
        // Needs the connection fields and both passwords.
        (Section::DevicePush, "enabled", json!(true)),
        (Section::Browser, "crawl", json!("not a url")),
        (Section::History, "retention_days", json!(0)),
    ] {
        let mut changed = defaults.section(section);
        changed[field] = value;
        let settings = defaults.with_section(section, changed).unwrap();
        assert!(settings.checked(section, &config()).is_err(), "{field}");
    }
}
