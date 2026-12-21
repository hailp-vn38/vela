use std::time::Duration;

use super::{
    GATEWAY_MODEL_ADAPTER, gateway_model_config, gateway_model_snapshot,
    materialize_gateway_model, materialize_gateway_models, voice_limits,
};
use crate::{
    config::AppConfig,
    providers::{
        ProviderBuildContext, database_loader::ProviderMaterializationContext,
        loader::LoadedProviders,
    },
    workers::ProviderRuntimeAdmission,
};
use ::llm_gateway::{GatewayModel, GatewayModelSettings, ModelRef};

fn row(id: i64, model_ref: &str) -> GatewayModel {
    GatewayModel {
        id,
        settings: GatewayModelSettings::new(
            ModelRef::parse(model_ref).unwrap(),
            "GPT-6 Luna".to_owned(),
        ),
        created_at: 1,
        updated_at: 1,
    }
}

#[test]
fn gateway_snapshot_materializes_its_llm_runtime_under_the_gateway_key() {
    let snapshot = gateway_model_snapshot(&row(7, "openai_codex/gpt-6-luna"));
    assert_eq!(snapshot.key, "gateway:cx/gpt-6-luna");
    assert_eq!(snapshot.adapter, GATEWAY_MODEL_ADAPTER);
    assert_eq!(snapshot.id, 7);
    assert!(snapshot.revision > 0);

    let context = ProviderBuildContext::isolated();
    let catalog = materialize_gateway_model(
        &snapshot,
        ProviderRuntimeAdmission::new(1, 1),
        &ProviderMaterializationContext {
            build_context: &context,
            metering: None,
        },
    )
    .unwrap();
    assert!(catalog.llm.contains_key("gateway:cx/gpt-6-luna"));
}

/// Voice takes a Standard row's limits capped at 30 s to first byte and idle, and 60 s in total.
#[test]
fn a_standard_row_gives_voice_30_30_and_60_second_limits() {
    let limits = voice_limits(&gateway_model_config(&row(7, "cx/gpt-6-luna")));

    assert_eq!(limits.first_byte, Duration::from_secs(30));
    assert_eq!(limits.idle, Duration::from_secs(30));
    assert_eq!(limits.max_total, Duration::from_secs(60));
}

#[test]
fn a_row_tighter_than_the_voice_cap_keeps_its_own_limit() {
    let mut model = row(7, "cx/gpt-6-luna");
    model.settings.first_byte_ms = Some(10_000);

    let limits = voice_limits(&gateway_model_config(&model));

    assert_eq!(limits.first_byte, Duration::from_secs(10));
    assert_eq!(limits.idle, Duration::from_secs(30));
}

/// `timeout_ms` accepts up to 600 s, but Voice never waits longer than 60 s in total.
#[test]
fn a_row_with_a_long_timeout_still_gives_voice_a_60_second_total() {
    let mut config = gateway_model_config(&row(7, "cx/gpt-6-luna"));
    config.timeout_ms = 300_000;

    let limits = voice_limits(&config);

    assert_eq!(limits.max_total, Duration::from_secs(60));
}

#[test]
fn a_row_tighter_than_60_seconds_keeps_its_own_total() {
    let mut model = row(7, "cx/gpt-6-luna");
    model.settings.max_total_ms = Some(20_000);

    let limits = voice_limits(&gateway_model_config(&model));

    assert_eq!(limits.max_total, Duration::from_secs(20));
}

#[test]
fn a_changed_row_gets_a_new_revision() {
    let mut edited = row(7, "cx/gpt-6-luna");
    let before = gateway_model_snapshot(&edited);
    edited.settings.max_tokens = Some(4096);
    let after = gateway_model_snapshot(&edited);
    assert_eq!(before.key, after.key);
    assert_ne!(before.revision, after.revision);
}

fn app_config() -> AppConfig {
    toml::from_str(
        r#"
        [server]
        bind = "127.0.0.1:0"
        public_ws_url = "ws://127.0.0.1:0/voice/v1/"

        "#,
    )
    .unwrap()
}

/// Startup without the runtime manager builds each enabled row the way the manager builds it,
/// so the ref resolves to the same runtime in both startup modes.
#[test]
fn startup_registers_the_runtime_of_each_enabled_row_under_its_ref() {
    let mut disabled = row(8, "cc/claude-off");
    disabled.settings.enabled = false;
    let context = ProviderBuildContext::isolated();
    let mut loaded = LoadedProviders::default();

    materialize_gateway_models(
        &[row(7, "cx/gpt-6-luna"), disabled],
        &app_config(),
        &ProviderMaterializationContext {
            build_context: &context,
            metering: None,
        },
        &mut loaded,
    );

    assert!(loaded.providers.llm.contains_key("gateway:cx/gpt-6-luna"));
    assert!(loaded.runtimes.llm.contains_key("gateway:cx/gpt-6-luna"));
    assert!(!loaded.providers.llm.contains_key("gateway:cc/claude-off"));
    assert!(!loaded.runtimes.llm.contains_key("gateway:cc/claude-off"));
}
