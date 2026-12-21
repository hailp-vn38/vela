//! `run`: one Gateway Call against a gateway model, returned as an `InferenceStream`.

use super::{
    Caller, InferenceApi, InferenceError,
    catalog::ApiModel,
    stream::{InferenceStream, UsageRecorder},
    watchdog::Watchdog,
};
use crate::{
    providers::{
        gateway_model::{gateway_model_config, gateway_model_snapshot},
        llm::{LlmError, LlmRequest, UsageSource},
    },
    services::provider::runtime::RuntimeError,
};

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
        self.start(
            model,
            req.with_usage_source(UsageSource::InferenceApi),
            recorder,
        )
        .await
    }

    /// Acquires the model's runtime through the runtime manager, takes a Background slot, then
    /// opens the call under the row's Request Limits. The stream owns the lease and the slot.
    async fn start(
        &self,
        model: &ApiModel,
        req: LlmRequest,
        usage: UsageRecorder,
    ) -> Result<InferenceStream, InferenceError> {
        let runtime = self.runtime.get().ok_or(InferenceError::Unavailable)?;
        let snapshot = gateway_model_snapshot(&model.row);
        let key = snapshot.key.clone();
        let lease = runtime
            .acquire_gateway_until(snapshot, runtime.admission_deadline())
            .await
            .map_err(map_runtime_error)?;
        let llm = lease
            .runtimes()
            .and_then(|runtimes| runtimes.llm(&key).ok())
            .ok_or(InferenceError::Unavailable)?;
        // Without a Background slot at all, a retry cannot help: say the model is unavailable.
        if !llm.has_background_capacity() {
            return Err(InferenceError::Unavailable);
        }
        let permit = llm
            .admit_background()
            .map_err(|_| InferenceError::RateLimited {
                retry_after_secs: None,
            })?;
        // The row's own limits, not the tighter ones Voice runs under.
        let watchdog = Watchdog::start(gateway_model_config(&model.row).resolved_limits());
        let provider = llm.provider();
        let events = tokio::time::timeout_at(watchdog.deadline(), provider.stream(req))
            .await
            .map_err(|_| InferenceError::Upstream(LlmError::Timeout))?
            .map_err(map_llm_error)?;
        Ok(InferenceStream::new(events, watchdog, lease, permit, usage))
    }

    /// Persists pending key usage now instead of waiting for the periodic flush.
    pub async fn flush_usage(&self) -> Result<(), InferenceError> {
        match &self.usage {
            Some(ledger) => ledger.flush().await.map_err(|_| InferenceError::Internal),
            None => Ok(()),
        }
    }
}

/// A busy model has no lease to hand out, so the client gets a rate limit. Other runtime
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
/// The caller's key was checked already, so an `Unauthorized` upstream is the gateway's account
/// that needs logging in again: a server-side problem the client cannot fix by retrying elsewhere.
pub(crate) fn map_llm_error(error: LlmError) -> InferenceError {
    match error {
        LlmError::RateLimited { retry_after_secs } => {
            InferenceError::RateLimited { retry_after_secs }
        }
        LlmError::Rejected | LlmError::UnsupportedCapability(_) | LlmError::Unauthorized => {
            InferenceError::Unavailable
        }
        other => InferenceError::Upstream(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
