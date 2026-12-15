use std::time::Duration;

use super::GatewayModelConfig;

#[test]
fn profile_resolve_legacy_60s_does_not_cap_standard_or_agentic() {
    let raw = r#"{"binding":"pool:openai_codex","model":"gpt-5.3-codex","timeout_ms":60000}"#;
    let cfg: GatewayModelConfig = serde_json::from_str(raw).expect("parse the model config");
    assert!(cfg.valid());
    let limits = cfg.resolved_limits();
    assert_eq!(limits.first_byte, Duration::from_secs(120));
    assert_eq!(limits.idle, Duration::from_secs(90));
    assert_eq!(limits.max_total, Duration::from_secs(600));

    let muse_raw = r#"{"binding":"pool:muse","model":"muse-chat","timeout_ms":60000}"#;
    let muse_cfg: GatewayModelConfig = serde_json::from_str(muse_raw).expect("parse muse");
    assert!(muse_cfg.valid());
    let muse_limits = muse_cfg.resolved_limits();
    assert_eq!(muse_limits.first_byte, Duration::from_secs(180));
    assert_eq!(muse_limits.idle, Duration::from_secs(180));
    assert_eq!(muse_limits.max_total, Duration::from_secs(1800));
}
