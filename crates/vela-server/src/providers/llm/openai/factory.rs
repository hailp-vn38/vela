use std::sync::Arc;

use crate::{
    config::LlmInstanceConfig,
    providers::{
        LlmProvider, ProviderLoadError,
        factory::{LlmFactory, ProviderBuildContext},
        llm::{gateway::LlmGatewayProvider, openai::provider::ConfiguredOpenAiLlm},
    },
};

pub(super) struct OpenAiFactory;

impl LlmFactory for OpenAiFactory {
    fn adapter(&self) -> &'static str {
        "openai"
    }

    fn build(
        &self,
        config: &LlmInstanceConfig,
        context: &ProviderBuildContext,
    ) -> Result<Arc<dyn LlmProvider>, ProviderLoadError> {
        #[allow(irrefutable_let_patterns)] // Qualification builds add another LLM variant.
        let LlmInstanceConfig::Openai(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "OpenAI factory received qualification config".into(),
            ));
        };
        if options.model.trim().is_empty() {
            return Err(ProviderLoadError::Configuration(
                "OpenAI model is required".into(),
            ));
        }
        if options.gateway_binding.is_some() {
            return LlmGatewayProvider::from_openai_config_with_context(options, context)
                .map(|provider| Arc::new(provider) as Arc<dyn LlmProvider>)
                .map_err(|_| {
                    ProviderLoadError::Provider(
                        "OpenAI gateway provider initialization failed".into(),
                    )
                });
        }
        Ok(Arc::new(
            ConfiguredOpenAiLlm::from_config(options).map_err(|_| {
                ProviderLoadError::Provider("OpenAI provider initialization failed".into())
            })?,
        ))
    }
}

pub(super) static FACTORY: OpenAiFactory = OpenAiFactory;
