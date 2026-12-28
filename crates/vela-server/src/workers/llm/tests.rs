use std::sync::Arc;

use futures_util::stream;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::{
    providers::llm::{LlmError, LlmEventStream},
    services::provider_diagnostic::{
        ProviderDiagnosticOperation, ProviderDiagnosticOperationError,
    },
};

#[tokio::test]
async fn llm_voice_start_wait_starts_when_capacity_is_released_before_deadline() {
    let runtime = LlmRuntime::new(
        Arc::new(ScriptedLlm {
            events: vec![Ok(LlmEvent::Finished)],
        }),
        1,
        Duration::from_secs(1),
    );
    let mut events = runtime.register_session("waiting-session", 4);
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let identity = crate::workers::WorkerIdentity::new("waiting-session", 1, 1);
    let mut wait = match runtime.start_or_wait(
        identity.clone(),
        LlmRequest::text_turn("hello".into()),
        CancellationToken::new(),
        now,
        now + Duration::from_secs(1),
    ) {
        LlmStart::Waiting(wait) => wait,
        _ => panic!("occupied LLM capacity should create a wait"),
    };

    assert!(matches!(
        wait.poll(now + Duration::from_millis(100)),
        LlmStartPoll::Pending
    ));
    drop(held);
    assert!(matches!(
        wait.poll(now + Duration::from_millis(200)),
        LlmStartPoll::Started(())
    ));
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), events.recv())
            .await
            .expect("started operation terminates")
            .expect("session route remains registered"),
        LlmRuntimeEvent::Finished { identity: actual } if actual == identity
    ));
}

#[tokio::test]
async fn llm_voice_start_wait_refuses_at_deadline_without_starting_operation() {
    let runtime = LlmRuntime::new(Arc::new(OpenStreamFailure), 1, Duration::from_secs(1));
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let deadline = now + Duration::from_secs(1);
    let mut wait = match runtime.start_or_wait(
        crate::workers::WorkerIdentity::new("expired-session", 1, 1),
        LlmRequest::text_turn("hello".into()),
        CancellationToken::new(),
        now,
        deadline,
    ) {
        LlmStart::Waiting(wait) => wait,
        _ => panic!("occupied LLM capacity should create a wait"),
    };

    assert!(matches!(wait.poll(deadline), LlmStartPoll::Refused));
    assert_eq!(runtime.admission.active_work(), 1);
    drop(held);
    assert_eq!(runtime.admission.active_work(), 0);
}

#[test]
fn llm_voice_start_without_async_runtime_fails_without_capacity_refusal() {
    let runtime = LlmRuntime::new(Arc::new(OpenStreamFailure), 1, Duration::from_secs(1));
    let now = std::time::Instant::now();

    assert!(matches!(
        runtime.start_or_wait(
            crate::workers::WorkerIdentity::new("no-runtime-session", 1, 1),
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
            now,
            now + Duration::from_secs(1),
        ),
        LlmStart::Failed
    ));
    assert_eq!(runtime.admission.active_work(), 0);
}

#[tokio::test]
async fn llm_voice_start_with_zero_wait_refuses_without_queueing() {
    let runtime = LlmRuntime::new(Arc::new(OpenStreamFailure), 1, Duration::from_secs(1));
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();

    assert!(matches!(
        runtime.start_or_wait(
            crate::workers::WorkerIdentity::new("fail-fast-session", 1, 1),
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
            now,
            now,
        ),
        LlmStart::Refused
    ));
    drop(held);
    // No ticket was queued, so Diagnostic work is not held back by a phantom wait.
    assert!(
        runtime
            .admission
            .try_admit(crate::workers::ProviderWorkloadClass::Diagnostic)
            .is_ok()
    );
}

struct ScriptedLlm {
    events: Vec<Result<LlmEvent, LlmError>>,
}

struct OpenStreamFailure;

#[async_trait::async_trait]
impl LlmProvider for OpenStreamFailure {
    fn adapter(&self) -> &'static str {
        "open-stream-failure"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        Err(LlmError::Failed)
    }
}

#[async_trait::async_trait]
impl LlmProvider for ScriptedLlm {
    fn adapter(&self) -> &'static str {
        "scripted"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        Ok(Box::pin(stream::iter(self.events.clone())))
    }
}

#[tokio::test]
async fn diagnostic_collects_text_from_a_tool_free_independent_request() {
    let runtime = LlmRuntime::new(
        Arc::new(ScriptedLlm {
            events: vec![
                Ok(LlmEvent::TextDelta("xin ".into())),
                Ok(LlmEvent::TextDelta("chao".into())),
                Ok(LlmEvent::Finished),
            ],
        }),
        2,
        Duration::from_secs(1),
    );

    let mut operation = runtime.diagnostic(LlmRequest::text_turn("hello".into()), 32 * 1024);
    assert_eq!(
        operation.execute(CancellationToken::new()).await,
        Ok("xin chao".into())
    );
}

#[test]
fn llm_shutdown_closes_waiting_voice_admission() {
    let runtime = LlmRuntime::new(Arc::new(OpenStreamFailure), 1, Duration::from_secs(1));
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let mut waiting = match runtime
        .admission
        .admit_voice(now, now + Duration::from_secs(1))
    {
        crate::workers::VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("occupied LLM quota should create a wait"),
    };

    assert!(!runtime.shutdown_acknowledged());
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        crate::workers::AdmissionWaitPoll::Refused
    ));
    drop(held);
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test]
async fn diagnostic_rejects_tool_calls_and_oversized_text() {
    let tool_runtime = LlmRuntime::new(
        Arc::new(ScriptedLlm {
            events: vec![Ok(LlmEvent::ToolCall(ToolCall {
                id: "call-1".into(),
                name: "should_not_run".into(),
                arguments: serde_json::json!({}),
                signature: None,
            }))],
        }),
        2,
        Duration::from_secs(1),
    );
    let mut tool_operation = tool_runtime.diagnostic(LlmRequest::text_turn("hello".into()), 16);
    assert_eq!(
        tool_operation.execute(CancellationToken::new()).await,
        Err(ProviderDiagnosticOperationError::InvalidResponse)
    );

    let oversized_runtime = LlmRuntime::new(
        Arc::new(ScriptedLlm {
            events: vec![Ok(LlmEvent::TextDelta("12345".into()))],
        }),
        2,
        Duration::from_secs(1),
    );
    let mut oversized_operation =
        oversized_runtime.diagnostic(LlmRequest::text_turn("hello".into()), 4);
    assert_eq!(
        oversized_operation.execute(CancellationToken::new()).await,
        Err(ProviderDiagnosticOperationError::InvalidResponse)
    );
}

#[tokio::test]
async fn session_reports_an_open_stream_failure_without_exposing_provider_details() {
    let runtime = LlmRuntime::new(Arc::new(OpenStreamFailure), 1, Duration::from_secs(1));
    let mut events = runtime.register_session("session", 1);
    let identity = WorkerIdentity::new("session", 1, 1);

    runtime
        .start(
            identity.clone(),
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
        )
        .expect("the operation starts");

    assert_eq!(
        events.recv().await,
        Some(LlmRuntimeEvent::Failed {
            identity,
            reason: LlmFailureReason::OpenStream,
        })
    );
}

#[tokio::test]
async fn diagnostic_acknowledges_rejection_but_not_ambiguous_stream_failure() {
    for (error, acknowledged) in [
        (LlmError::Rejected, true),
        (LlmError::Unauthorized, true),
        (
            LlmError::RateLimited {
                retry_after_secs: None,
            },
            true,
        ),
        (LlmError::Transient, true),
        (LlmError::Failed, false),
        (LlmError::Timeout, false),
        (LlmError::ToolOutcomeUnknown, false),
    ] {
        let runtime = LlmRuntime::new(
            Arc::new(ScriptedLlm {
                events: vec![Err(error.clone())],
            }),
            2,
            Duration::from_secs(1),
        );
        let mut operation = runtime.diagnostic(LlmRequest::text_turn("hello".into()), 1024);
        assert_eq!(
            operation.execute(CancellationToken::new()).await,
            Err(ProviderDiagnosticOperationError::Failed((&error).into())),
        );
        operation.cancel_exact();
        assert_eq!(
            operation.await_terminal_acknowledgement().await,
            acknowledged
        );
    }
}

#[tokio::test(start_paused = true)]
async fn voice_ignores_activity() {
    struct ActivityPulseLlm;

    #[async_trait::async_trait]
    impl LlmProvider for ActivityPulseLlm {
        fn adapter(&self) -> &'static str {
            "activity-pulse"
        }

        async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
            let s = stream::unfold(0u32, |step| async move {
                if step < 10 {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    Some((Ok(LlmEvent::Activity), step + 1))
                } else if step == 10 {
                    Some((Ok(LlmEvent::TextDelta("late".into())), step + 1))
                } else if step == 11 {
                    Some((Ok(LlmEvent::Finished), step + 1))
                } else {
                    None
                }
            });
            Ok(Box::pin(s))
        }
    }

    let runtime = LlmRuntime::new(Arc::new(ActivityPulseLlm), 1, Duration::from_secs(1));
    let mut events = runtime.register_session("session", 1);
    let identity = WorkerIdentity::new("session", 1, 1);

    runtime
        .start(
            identity.clone(),
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
        )
        .expect("the operation starts");

    assert_eq!(
        events.recv().await,
        Some(LlmRuntimeEvent::Failed {
            identity,
            reason: LlmFailureReason::TimedOut,
        })
    );
}
