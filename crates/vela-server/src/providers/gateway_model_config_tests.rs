use std::time::Duration;

use super::GatewayModelConfig;

#[test]
fn profile_resolve_legacy_60s_does_not_cap_standard() {
    let raw = r#"{"binding":"pool:openai_codex","model":"gpt-5.3-codex","timeout_ms":60000}"#;
    let cfg: GatewayModelConfig = serde_json::from_str(raw).expect("parse the model config");
    assert!(cfg.valid());
    let limits = cfg.resolved_limits();
    assert_eq!(limits.first_byte, Duration::from_secs(120));
    assert_eq!(limits.idle, Duration::from_secs(90));
    assert_eq!(limits.max_total, Duration::from_secs(600));
}
