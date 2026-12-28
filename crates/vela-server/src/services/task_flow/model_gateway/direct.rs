use url::Url;

use crate::{
    config::SecretString,
    providers::llm::{
        GenerationOverrides, LlmError, LlmEventStream, LlmRequest, openai::responses,
    },
};

use super::super::agent_settings::ResolvedLlmProvider;

pub(super) struct DirectRoute {
    endpoint: Url,
    key: SecretString,
    generation: GenerationOverrides,
}

impl DirectRoute {
    pub(super) fn new(provider: &ResolvedLlmProvider) -> Option<Self> {
        let key = provider
            .api_key
            .clone()
            .filter(|key| !key.expose().trim().is_empty())?;
        let mut base_url = Url::parse(&provider.base_url).ok()?;
        if !matches!(base_url.scheme(), "http" | "https") {
            return None;
        }
        if !base_url.path().ends_with('/') {
            base_url.set_path(&format!("{}/", base_url.path()));
        }
        let endpoint = base_url.join("responses").ok()?;
        Some(Self {
            endpoint,
            key,
            generation: GenerationOverrides {
                max_tokens: Some(provider.clamped_max_tokens()),
                temperature_percent: provider.temperature_percent,
                reasoning_effort: provider.reasoning_effort.clone(),
            },
        })
    }

    pub(super) async fn open(
        &self,
        http: &reqwest::Client,
        model: &str,
        mut request: LlmRequest,
    ) -> Result<LlmEventStream, LlmError> {
        let mut generation = request.generation.take().unwrap_or_default();
        generation.max_tokens = generation.max_tokens.or(self.generation.max_tokens);
        generation.temperature_percent = generation
            .temperature_percent
            .or(self.generation.temperature_percent);
        generation.reasoning_effort = generation
            .reasoning_effort
            .or_else(|| self.generation.reasoning_effort.clone());
        request.generation = Some(generation);
        responses::open_turn(
            http,
            self.endpoint.clone(),
            self.key.expose(),
            model,
            &request,
            responses::Truncated::Fail,
        )
        .await
    }
}
