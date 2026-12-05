//! `run`: one Gateway Call against a Pool Model, returned as an `InferenceStream`.

use super::{
    Caller, InferenceApi, InferenceError,
    catalog::ApiModel,
    stream::{InferenceStream, UsageRecorder},
};
use crate::{
    providers::llm::{LlmError, LlmEventStream, LlmRequest, UsageSource},
    services::provider::{
        SnapshotError, desired_provider_by_key,
        runtime::{ResourceLease, RuntimeError},
    },
};

impl InferenceApi {
    /// Runs one request against the model's Pool Model. Every failure after the caller is known
    /// counts once as a failed call for that key (C2), because the recorder drops with it.
    pub async fn run(
        &self,
        caller: &Caller,
        model: &ApiModel,
        req: LlmRequest,
    ) -> Result<InferenceStream, InferenceError> {
        // `usage` is only absent without a database, and then `authenticate` already failed.
        let ledger = self.usage.clone().ok_or(InferenceError::Internal)?;
        let recorder = UsageRecorder::new(ledger, caller.key_id, model.model_id.clone());
        let (lease, events) = self
            .start(model, req.with_usage_source(UsageSource::InferenceApi))
            .await?;
        Ok(InferenceStream::new(events, lease, recorder))
    }

    async fn start(
        &self,
        model: &ApiModel,
        req: LlmRequest,
    ) -> Result<(ResourceLease, LlmEventStream), InferenceError> {
        let database = self.database.as_ref().ok_or(InferenceError::Internal)?;
        let runtime = self.runtime.get().ok_or(InferenceError::Unavailable)?;
        let snapshot = desired_provider_by_key(database, &model.provider_key, Some("llm"))
            .await
            .map_err(snapshot_error)?;
        let lease = runtime
            .acquire_until(snapshot, runtime.admission_deadline())
            .await
            .map_err(map_runtime_error)?;
        let provider = lease
            .runtimes()
            .and_then(|runtimes| runtimes.llm(&model.provider_key).ok())
            .map(|runtime| runtime.provider())
            .ok_or(InferenceError::Unavailable)?;
        let events = provider.stream(req).await.map_err(map_llm_error)?;
        Ok((lease, events))
    }

    /// Persists pending key usage now instead of waiting for the periodic flush.
    pub async fn flush_usage(&self) -> Result<(), InferenceError> {
        match &self.usage {
            Some(ledger) => ledger.flush().await.map_err(|_| InferenceError::Internal),
            None => Ok(()),
        }
    }
}

fn snapshot_error(error: SnapshotError) -> InferenceError {
    match error {
        SnapshotError::Database => InferenceError::Internal,
        _ => InferenceError::Unavailable,
    }
}

/// A busy pool has no lease to hand out, so the client gets a rate limit. Other runtime
/// failures are not the client's to retry against a specific limit and stay `model_unavailable`.
fn map_runtime_error(error: RuntimeError) -> InferenceError {
    match error {
        RuntimeError::Busy => InferenceError::RateLimited {
            retry_after_secs: None,
        },
        _ => InferenceError::Unavailable,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::provider::runtime::RuntimeError;

    #[test]
    fn busy_runtime_maps_to_rate_limited_and_other_runtime_errors_to_unavailable() {
        assert!(matches!(
            map_runtime_error(RuntimeError::Busy),
            InferenceError::RateLimited {
                retry_after_secs: None
            }
        ));
        for error in [
            RuntimeError::Timeout,
            RuntimeError::MemoryPressure,
            RuntimeError::Unavailable,
            RuntimeError::Quarantined,
            RuntimeError::ArtifactsNotReady,
            RuntimeError::Configuration,
            RuntimeError::ShuttingDown,
        ] {
            assert!(matches!(
                map_runtime_error(error),
                InferenceError::Unavailable
            ));
        }
    }
}
