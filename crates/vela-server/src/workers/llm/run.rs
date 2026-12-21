//! Drives one Voice Session LLM operation: the provider stream under its Request Limits, and the
//! terminal event the session actor receives.

use std::sync::Arc;

use futures_util::StreamExt;
use orchestrator::RequestLimits;
use tokio::{sync::mpsc, time::Instant};
use tokio_util::sync::CancellationToken;

use super::{LlmFailureReason, LlmRuntimeEvent};
use crate::{
    providers::{LlmError, LlmEvent, LlmProvider, llm::LlmRequest},
    workers::WorkerIdentity,
};

/// Whether a provider error came before the stream opened or while it ran.
#[derive(Clone, Copy)]
enum Phase {
    Open,
    Stream,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Stream => "stream",
        }
    }
}

fn failure_reason(error: &LlmError, phase: Phase) -> LlmFailureReason {
    match error {
        LlmError::RateLimited { .. } => LlmFailureReason::RateLimited,
        LlmError::Unauthorized => LlmFailureReason::Unauthorized,
        LlmError::Rejected | LlmError::UnsupportedCapability(_) => LlmFailureReason::Rejected,
        LlmError::Transient => LlmFailureReason::Transient,
        LlmError::Timeout => LlmFailureReason::TimedOut,
        LlmError::Failed | LlmError::ToolOutcomeUnknown => match phase {
            Phase::Open => LlmFailureReason::OpenStream,
            Phase::Stream => LlmFailureReason::Stream,
        },
    }
}

/// Logs the failure and returns it as the operation's terminal event.
fn failed(
    identity: &WorkerIdentity,
    reason: LlmFailureReason,
    phase: Phase,
    started_at: Instant,
) -> LlmRuntimeEvent {
    tracing::warn!(
        subsystem = "voice.llm",
        event = "llm_stream_failed",
        outcome = "failure",
        reason = reason.as_str(),
        phase = phase.as_str(),
        duration_ms = started_at.elapsed().as_millis() as u64,
        "LLM stream failed"
    );
    LlmRuntimeEvent::Failed {
        identity: identity.clone(),
        reason,
    }
}

/// Records a text or tool call as progress: `idle` counts from it, and the first one fixes the
/// time to first token.
fn note_progress(
    last_progress_at: &mut Option<Instant>,
    ttft_ms: &mut Option<u64>,
    started_at: Instant,
) {
    *last_progress_at = Some(Instant::now());
    if ttft_ms.is_none() {
        *ttft_ms = Some(started_at.elapsed().as_millis() as u64);
    }
}

/// Hands a progress event to the session. The session holds events back while its speech output
/// is full, so the send can wait for as long as the session does not read. The wait is bounded by
/// `max_total_at` and is not upstream silence, so `idle` does not apply to it.
async fn hand_over(
    route: &mpsc::Sender<LlmRuntimeEvent>,
    event: LlmRuntimeEvent,
    identity: &WorkerIdentity,
    started_at: Instant,
    max_total_at: Instant,
) -> Result<(), LlmRuntimeEvent> {
    match tokio::time::timeout_at(max_total_at, route.send(event)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_session_gone)) => Err(LlmRuntimeEvent::Cancelled {
            identity: identity.clone(),
        }),
        Err(_deadline) => Err(failed(
            identity,
            LlmFailureReason::TimedOut,
            Phase::Stream,
            started_at,
        )),
    }
}

/// Runs one operation under its Request Limits (ADR 0132). `first_byte` and `max_total` count from
/// before the stream opens, so the lease, refresh and failover of the open are inside them. Only
/// text and tool calls count as progress: `Activity` and `Usage` do not reset `idle`.
pub(super) async fn run_operation(
    provider: Arc<dyn LlmProvider>,
    identity: WorkerIdentity,
    request: LlmRequest,
    cancellation: CancellationToken,
    route: mpsc::Sender<LlmRuntimeEvent>,
    limits: RequestLimits,
) -> LlmRuntimeEvent {
    let started_at = Instant::now();
    let first_byte_at = started_at + limits.first_byte;
    let max_total_at = started_at + limits.max_total;
    let opened = tokio::select! {
        _ = cancellation.cancelled() => return LlmRuntimeEvent::Cancelled { identity },
        opened = tokio::time::timeout_at(first_byte_at.min(max_total_at), provider.stream(request)) => opened,
    };
    let mut stream = match opened {
        Err(_elapsed) => {
            return failed(
                &identity,
                LlmFailureReason::TimedOut,
                Phase::Open,
                started_at,
            );
        }
        Ok(Err(error)) => {
            return failed(
                &identity,
                failure_reason(&error, Phase::Open),
                Phase::Open,
                started_at,
            );
        }
        Ok(Ok(stream)) => stream,
    };
    let mut ttft_ms: Option<u64> = None;
    let mut tool_calls: u64 = 0;
    // The time of the latest text or tool call; `None` until the first one.
    let mut last_progress_at: Option<Instant> = None;
    loop {
        // Before any progress the next event is due by `first_byte`, then by `idle` after each
        // progress. Nothing is due past `max_total`.
        let due = last_progress_at
            .map_or(first_byte_at, |at| at + limits.idle)
            .min(max_total_at);
        let item = tokio::select! {
            _ = cancellation.cancelled() => return LlmRuntimeEvent::Cancelled { identity },
            item = tokio::time::timeout_at(due, stream.next()) => item,
        };
        let Ok(item) = item else {
            return failed(
                &identity,
                LlmFailureReason::TimedOut,
                Phase::Stream,
                started_at,
            );
        };
        match item {
            Some(Ok(LlmEvent::Activity)) | Some(Ok(LlmEvent::Usage(_))) => {}
            Some(Ok(LlmEvent::TextDelta(text))) => {
                let event = LlmRuntimeEvent::TextDelta {
                    identity: identity.clone(),
                    text,
                };
                if let Err(terminal) =
                    hand_over(&route, event, &identity, started_at, max_total_at).await
                {
                    return terminal;
                }
                note_progress(&mut last_progress_at, &mut ttft_ms, started_at);
            }
            Some(Ok(LlmEvent::ToolCall(call))) => {
                let event = LlmRuntimeEvent::ToolCall {
                    identity: identity.clone(),
                    call,
                };
                if let Err(terminal) =
                    hand_over(&route, event, &identity, started_at, max_total_at).await
                {
                    return terminal;
                }
                tool_calls = tool_calls.saturating_add(1);
                note_progress(&mut last_progress_at, &mut ttft_ms, started_at);
            }
            Some(Ok(LlmEvent::Finished)) => {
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
            // The stream closed without `Finished`: the answer is cut, not complete.
            None => {
                return failed(
                    &identity,
                    LlmFailureReason::Truncated,
                    Phase::Stream,
                    started_at,
                );
            }
            Some(Err(error)) => {
                return failed(
                    &identity,
                    failure_reason(&error, Phase::Stream),
                    Phase::Stream,
                    started_at,
                );
            }
        }
    }
}
