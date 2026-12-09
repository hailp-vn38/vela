use std::sync::Arc;

use news::{Llm, LlmError};
use orchestrator::{ModelGateway, ModelMessage, ModelRequest, ModelRole, RequestLimits};
use tokio_util::sync::CancellationToken;

pub(crate) struct NewsLlm {
    gateway: Arc<dyn ModelGateway>,
    provider_id: String,
    model_id: String,
}

impl NewsLlm {
    pub(crate) fn new(
        gateway: Arc<dyn ModelGateway>,
        provider_id: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        Self {
            gateway,
            provider_id: provider_id.into(),
            model_id: model_id.into(),
        }
    }
}

#[async_trait::async_trait]
impl Llm for NewsLlm {
    async fn complete(&self, system: &str, user: &str) -> Result<String, LlmError> {
        let request = ModelRequest {
            provider_id: self.provider_id.clone(),
            model_id: self.model_id.clone(),
            system: system.to_owned(),
            messages: vec![ModelMessage::text(ModelRole::User, user)],
            tools: Vec::new(),
            params: Default::default(),
            limits: RequestLimits::default(),
        };
        let response = self
            .gateway
            .complete(&request, &CancellationToken::new(), &|_| {})
            .await
            .map_err(|error| LlmError(error.message().to_owned()))?;
        Ok(response.text)
    }
}

#[cfg(test)]
#[path = "llm_tests.rs"]
mod tests;
