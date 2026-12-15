//! `run`: one Gateway Call against a catalog model, returned as an `InferenceStream`.

use super::{
    Caller, InferenceApi, InferenceError,
    catalog::ApiModel,
    stream::{InferenceStream, UsageRecorder},
};
use crate::providers::llm::{LlmError, LlmEventStream, LlmRequest, UsageSource};

impl InferenceApi {
    /// Runs one request against the model. Every failure after the caller is known counts once as
    /// a failed call for that key (C2), because the recorder drops with it.
    pub async fn run(
        &self,
        caller: &Caller,
        model: &ApiModel,
        req: LlmRequest,
    ) -> Result<InferenceStream, InferenceError> {
        // `usage` is only absent without a database, and then `authenticate` already failed.
        let ledger = self.usage.clone().ok_or(InferenceError::Internal)?;
        let recorder = UsageRecorder::new(ledger, caller.key_id, model.model_id.clone());
        let events = self
            .start(model, req.with_usage_source(UsageSource::InferenceApi))
            .await?;
        Ok(InferenceStream::new(events, recorder))
    }

    async fn start(&self, model: &ApiModel, req: LlmRequest) -> Result<LlmEventStream, InferenceError> {
        let provider = self.model_source().provider_for(model)?;
        provider.stream(req).await.map_err(map_llm_error)
    }

    /// Persists pending key usage now instead of waiting for the periodic flush.
    pub async fn flush_usage(&self) -> Result<(), InferenceError> {
        match &self.usage {
            Some(ledger) => ledger.flush().await.map_err(|_| InferenceError::Internal),
            None => Ok(()),
        }
    }
}

/// Maps a provider failure to what the client sees. Used before the first byte and mid-stream.
pub(crate) fn map_llm_error(error: LlmError) -> InferenceError {
    match error {
        LlmError::RateLimited { retry_after_secs } => {
            InferenceError::RateLimited { retry_after_secs }
        }
        LlmError::Rejected | LlmError::UnsupportedCapability(_) => InferenceError::Unavailable,
        other => InferenceError::Upstream(other),
    }
}
