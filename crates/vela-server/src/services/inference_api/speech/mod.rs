//! `speak`: text in, PCM out while later sentences are still being synthesized.
//!
//! Each sentence takes its own Background slot and worker and gives them back, so Voice waits for
//! one sentence at most, never for the whole text.

pub(crate) mod catalog;
mod pump;
mod segment;
mod stream;

pub use stream::SpeechStream;

use super::{Caller, InferenceApi, InferenceError, invoke::map_runtime_error};
use crate::{providers::llm::LlmError, services::inference_api::stream::UsageRecorder};
use pump::Pump;

/// The provider failed, or the audio stops before its end.
fn cut() -> InferenceError {
    InferenceError::Upstream(LlmError::Failed)
}

/// Sample rate of every `SpeechStream`, mono.
pub(crate) const SAMPLE_RATE_HZ: u32 = 24_000;

pub struct SpeechRequest {
    pub model: String,
    pub voice: Option<String>,
    pub input: String,
}

impl InferenceApi {
    /// Synthesizes the text with a TTS provider. Returns once the first audio exists, so every
    /// failure before that is an `Err` here. Dropping the stream cancels the work.
    pub async fn speak(
        &self,
        caller: &Caller,
        request: SpeechRequest,
    ) -> Result<SpeechStream, InferenceError> {
        let model = self.resolve_speech_model(&request.model).await?;
        let segments = segment::segments(&request.input);
        if segments.is_empty() {
            return Err(InferenceError::InvalidRequest {
                param: Some("input"),
            });
        }
        // `usage` is only absent without a database, and then `authenticate` already failed.
        let ledger = self.usage.clone().ok_or(InferenceError::Internal)?;
        let usage = UsageRecorder::new(ledger, caller.key_id, model.model_id.clone());

        let manager = self.runtime.get().ok_or(InferenceError::Unavailable)?;
        let key = model.provider.key.clone();
        let lease = manager
            .acquire_until(model.provider, manager.admission_deadline())
            .await
            .map_err(map_runtime_error)?;
        let runtime = lease
            .runtimes()
            .and_then(|runtimes| runtimes.tts(&key).ok())
            .ok_or(InferenceError::Unavailable)?;
        // The pool or the quota has room for Voice only: a retry cannot help.
        if !runtime.has_background_capacity() {
            return Err(InferenceError::Unavailable);
        }
        let selection = runtime
            .background_selection(request.voice.as_deref())
            .map_err(|_| InferenceError::InvalidRequest {
                param: Some("voice"),
            })?;

        let (mut stream, sink) = stream::channel(usage, self.stopping.child_token());
        tokio::spawn(Pump::new(runtime, lease, selection, sink).run(segments));
        stream.wait_for_audio().await?;
        Ok(stream)
    }
}
