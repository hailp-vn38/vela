use super::*;
use crate::{
    providers::llm::gateway::TimeoutProfile,
    services::llm_gateway::{GatewayModelSettings, ModelRef},
};

fn row(model_ref: &str, options_json: Option<&str>) -> GatewayModel {
    let mut settings = GatewayModelSettings::new(
        ModelRef::parse(model_ref).expect("model ref"),
        "Display".to_owned(),
    );
    settings.options_json = options_json.map(str::to_owned);
    GatewayModel {
        id: 7,
        settings,
        created_at: 0,
        updated_at: 0,
    }
}

#[test]
fn muse_row_takes_account_concurrency_from_options_json() {
    let orch = OrchestratorSectionConfig::default();

    let entry = gateway_model_entry(
        &row("mu/muse-image", Some(r#"{"account_concurrency":3}"#)),
        &orch,
    );

    assert_eq!(entry.provider_ref, "gateway:mu/muse-image");
    assert_eq!(
        entry.muse_options.as_ref().map(|o| o.account_concurrency),
        Some(3)
    );
    assert!(entry.is_muse_provider());
    assert!(entry.supports_tag("agent_task"));
}

#[test]
fn non_muse_row_is_not_muse_even_with_options_json() {
    let orch = OrchestratorSectionConfig::default();

    let entry = gateway_model_entry(
        &row("cx/gpt-6-luna", Some(r#"{"account_concurrency":3}"#)),
        &orch,
    );

    assert!(entry.muse_options.is_none());
    assert!(!entry.is_muse_provider());
    assert!(!entry.supports_tag("agent_task"));
}

#[test]
fn row_limits_and_tags_replace_the_orchestrator_defaults() {
    let orch = OrchestratorSectionConfig::default();
    let mut model = row("cx/gpt-6-luna", None);
    model.settings.max_tokens = Some(2_048);
    model.settings.context_limit_tokens = Some(64_000);
    model.settings.timeout_profile = Some("interactive".to_owned());
    model.settings.tags = vec!["chat".to_owned(), "vision".to_owned()];

    let entry = gateway_model_entry(&model, &orch);

    assert_eq!(entry.provider_ref, "gateway:cx/gpt-6-luna");
    assert_eq!(entry.model, "gpt-6-luna");
    assert_eq!(entry.base_url, "");
    assert_eq!(entry.max_tokens, 2_048);
    assert_eq!(entry.context_limit_tokens, 64_000);
    assert_eq!(entry.timeout_profile, Some(TimeoutProfile::Interactive));
    assert_eq!(entry.tags, ["chat", "vision"]);
    assert_eq!(
        entry.gateway_model.as_ref().map(ToString::to_string),
        Some("cx/gpt-6-luna".to_owned())
    );
    assert_eq!(entry.gateway_binding, None);
}
