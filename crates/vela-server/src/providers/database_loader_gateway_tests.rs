use super::materialize_gateway_entries;
use crate::{
    config::AppConfig,
    providers::{ProviderBuildContext, loader::LoadedProviders},
    services::{task_flow::ResolvedLlmProvider},
};
use ::llm_gateway::ModelRef;

fn config() -> AppConfig {
    toml::from_str(
        r#"
        [server]
        bind = "127.0.0.1:0"
        public_ws_url = "ws://127.0.0.1:0/voice/v1/"

        [provider_defaults]
        vad = "vad"
        asr = "asr"
        llm = "llm"
        tts = "tts"
        "#,
    )
    .unwrap()
}

fn gateway_entry(model_ref: &str) -> ResolvedLlmProvider {
    let model = ModelRef::parse(model_ref).unwrap();
    ResolvedLlmProvider {
        provider_ref: format!("gateway:{model}"),
        name: "Gateway".into(),
        source: "gateway",
        adapter: "gateway".into(),
        model: model.model().to_owned(),
        base_url: String::new(),
        api_key: None,
        gateway_binding: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 1_024,
        context_limit_tokens: 16_384,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".into()],
        muse_options: None,
        gateway_model: Some(model),
    }
}

#[test]
fn gateway_entries_register_a_runtime_under_their_ref() {
    let mut loaded = LoadedProviders::default();

    materialize_gateway_entries(
        &[gateway_entry("cx/gpt-6-luna")],
        &config(),
        &ProviderBuildContext::isolated(),
        None,
        &mut loaded,
    );

    assert!(loaded.providers.llm.contains_key("gateway:cx/gpt-6-luna"));
    assert!(loaded.runtimes.llm.contains_key("gateway:cx/gpt-6-luna"));
}

#[test]
fn entries_that_are_not_gateway_models_are_skipped() {
    let mut entry = gateway_entry("cx/gpt-6-luna");
    entry.gateway_model = None;
    let mut loaded = LoadedProviders::default();

    materialize_gateway_entries(
        &[entry],
        &config(),
        &ProviderBuildContext::isolated(),
        None,
        &mut loaded,
    );

    assert!(loaded.providers.llm.is_empty());
    assert!(loaded.runtimes.llm.is_empty());
}
