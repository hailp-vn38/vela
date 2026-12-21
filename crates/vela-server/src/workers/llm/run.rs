//! Drives one Voice Session LLM operation: the provider stream and the terminal event the session
//! actor receives.

use std::{sync::Arc, time::Instant};

use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{LlmFailureReason, LlmRuntimeEvent};
use crate::{
    providers::{LlmEvent, LlmProvider, llm::LlmRequest},
    workers::WorkerIdentity,
};

pub(super) async fn run_operation(
    provider: Arc<dyn LlmProvider>,
    identity: WorkerIdentity,
    request: LlmRequest,
    cancellation: CancellationToken,
    route: mpsc::Sender<LlmRuntimeEvent>,
) -> LlmRuntimeEvent {
    let started_at = Instant::now();
    let Ok(mut stream) = provider.stream(request).await else {
        tracing::warn!(
            subsystem = "voice.llm",
            event = "llm_stream_failed",
            outcome = "failure",
            reason = ?LlmFailureReason::OpenStream,
            duration_ms = started_at.elapsed().as_millis() as u64,
            "LLM provider failed to open stream"
        );
        return LlmRuntimeEvent::Failed {
            identity,
            reason: LlmFailureReason::OpenStream,
        };
    };
    let mut ttft_ms: Option<u64> = None;
    let mut tool_calls: u64 = 0;
    loop {
        tokio::select! {
            _ = cancellation.cancelled() => return LlmRuntimeEvent::Cancelled { identity },
            item = stream.next() => match item {
                Some(Ok(LlmEvent::Activity)) => {}
                Some(Ok(LlmEvent::Usage(_))) => {}
                Some(Ok(LlmEvent::TextDelta(text))) => {
                    if ttft_ms.is_none() {
                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                    }
                    if route.send(LlmRuntimeEvent::TextDelta { identity: identity.clone(), text }).await.is_err() {
                        return LlmRuntimeEvent::Cancelled { identity };
                    }
                }
                Some(Ok(LlmEvent::ToolCall(call))) => {
                    if ttft_ms.is_none() {
                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                    }
                    tool_calls = tool_calls.saturating_add(1);
                    if route.send(LlmRuntimeEvent::ToolCall { identity: identity.clone(), call }).await.is_err() {
                        return LlmRuntimeEvent::Cancelled { identity };
                    }
                }
                Some(Ok(LlmEvent::Finished)) | None => {
                    let duration_ms = started_at.elapsed().as_millis() as u64;
                    tracing::info!(
                        subsystem = "voice.llm",
                        event = "llm_stream_completed",
                        outcome = "success",
                        duration_ms,
                        ttft_ms = ttft_ms.unwrap_or(duration_ms),
                        tool_calls,
                        "LLM stream completed"
                    );
                    return LlmRuntimeEvent::Finished { identity };
                }
                Some(Err(_)) => {
                    tracing::warn!(
                        subsystem = "voice.llm",
                        event = "llm_stream_failed",
                        outcome = "failure",
                        reason = ?LlmFailureReason::Stream,
                        duration_ms = started_at.elapsed().as_millis() as u64,
                        "LLM stream failed mid-turn"
                    );
                    return LlmRuntimeEvent::Failed {
                        identity,
                        reason: LlmFailureReason::Stream,
                    };
                }
            },
        }
    }
}
