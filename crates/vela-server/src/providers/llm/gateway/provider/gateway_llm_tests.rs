use crate::{
    providers::{ProviderBuildContext, llm::LlmCapabilityTag, llm::LlmProvider},
    services::llm_gateway::ModelRef,
};

use super::super::super::config::LlmGatewayConfig;
use super::{Backend, GatewayLlmProvider};

fn config(model: &ModelRef, tags: &[&str], account_concurrency: Option<usize>) -> LlmGatewayConfig {
    LlmGatewayConfig {
        gateway_binding: model.binding(),
        model: model.model().to_owned(),
        base_url: None,
        timeout_ms: 300_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(4_096),
        context_limit_tokens: Some(128_000),
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(tags.iter().map(|tag| (*tag).to_owned()).collect()),
        account_concurrency,
        cdp_port: None,
        headless: None,
    }
}

#[test]
fn muse_model_is_built_as_muse_with_its_account_concurrency() {
    let model = ModelRef::parse("mu/muse-image").expect("model ref");
    let config = config(&model, &["chat", "vision", "image", "video"], Some(3));

    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::isolated())
        .expect("muse provider");

    let Backend::Muse(muse) = &provider.backend else {
        panic!("a mu/* ref is served by MuseProvider");
    };
    assert_eq!(muse.config.account_concurrency, Some(3));
    assert!(provider.agent_task().is_some());
    assert!(provider.durable_media().is_some());
    assert!(provider.supports_tag(LlmCapabilityTag::Image));
}

#[test]
fn other_vendors_call_the_facade_and_have_no_muse_task_or_media() {
    let model = ModelRef::parse("cx/gpt-6-luna").expect("model ref");
    let config = config(&model, &["chat"], None);

    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::isolated())
        .expect("facade provider");

    assert!(matches!(provider.backend, Backend::Facade(_)));
    assert!(provider.agent_task().is_none());
    assert!(provider.durable_media().is_none());
    assert!(provider.supports_tag(LlmCapabilityTag::Chat));
    assert!(!provider.supports_tag(LlmCapabilityTag::Audio));
}
