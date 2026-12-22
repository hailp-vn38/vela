//! Request Limits of a Voice operation (ADR 0132). `first_byte`, `idle` and `max_total` are
//! enforced inside `run_operation`; only text and tool calls count as progress; every `LlmError`
//! maps to a failure reason, both when the stream opens and while it runs.

use std::sync::Arc;

use futures_util::{StreamExt, stream};
use orchestrator::RequestLimits;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::{
    providers::llm::{LlmError, LlmEventStream},
    services::provider_diagnostic::{
        ProviderDiagnosticOperation, ProviderDiagnosticOperationError,
    },
    workers::ProviderRuntimeAdmission,
};

/// Limits in whole seconds: first byte, idle, total.
fn limits(first_byte: u64, idle: u64, max_total: u64) -> RequestLimits {
    RequestLimits {
        first_byte: Duration::from_secs(first_byte),
        idle: Duration::from_secs(idle),
        max_total: Duration::from_secs(max_total),
        fast_retries: 0,
    }
}

/// Opens its stream after `open_delay`, failing with `open_error` when one is set.
struct Upstream<F> {
    open_delay: Duration,
    open_error: Option<LlmError>,
    make: F,
}

#[async_trait::async_trait]
impl<F> LlmProvider for Upstream<F>
where
    F: Fn() -> LlmEventStream + Send + Sync + 'static,
{
    fn adapter(&self) -> &'static str {
        "upstream"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        tokio::time::sleep(self.open_delay).await;
        match &self.open_error {
            Some(error) => Err(error.clone()),
            None => Ok((self.make)()),
        }
    }
}

fn upstream(
    open_delay: Duration,
    open_error: Option<LlmError>,
    make: impl Fn() -> LlmEventStream + Send + Sync + 'static,
) -> Arc<dyn LlmProvider> {
    Arc::new(Upstream {
        open_delay,
        open_error,
        make,
    })
}

fn events(items: Vec<Result<LlmEvent, LlmError>>) -> LlmEventStream {
    Box::pin(stream::iter(items))
}

fn never() -> LlmEventStream {
    Box::pin(stream::pending())
}

fn text_then_silence() -> LlmEventStream {
    Box::pin(stream::iter(vec![Ok(LlmEvent::TextDelta("a".into()))]).chain(stream::pending()))
}

/// One `Activity` every `gap`, forever.
fn activity_every(gap: Duration) -> LlmEventStream {
    Box::pin(stream::unfold((), move |()| async move {
        tokio::time::sleep(gap).await;
        Some((Ok(LlmEvent::Activity), ()))
    }))
}

/// `count` text deltas, one every `gap`, then `Finished`.
fn paced_deltas(gap: Duration, count: u32) -> LlmEventStream {
    Box::pin(stream::unfold(0u32, move |step| async move {
        if step == count {
            return Some((Ok(LlmEvent::Finished), step + 1));
        }
        if step > count {
            return None;
        }
        tokio::time::sleep(gap).await;
        Some((Ok(LlmEvent::TextDelta("x".into())), step + 1))
    }))
}

/// Runs one Voice operation and returns its terminal event with the time it took. Text deltas are
/// skipped: only the terminal event decides the outcome.
async fn run_voice(
    provider: Arc<dyn LlmProvider>,
    limits: RequestLimits,
) -> (LlmRuntimeEvent, Duration) {
    let runtime =
        LlmRuntime::new_with_limits(provider, ProviderRuntimeAdmission::new(1, 1), limits);
    let mut events = runtime.register_session("session", 64);
    let identity = WorkerIdentity::new("session", 1, 1);
    let started = tokio::time::Instant::now();
    runtime
        .start(
            identity,
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
        )
        .expect("the operation starts");
    loop {
        match events.recv().await.expect("a terminal event") {
            LlmRuntimeEvent::TextDelta { .. } | LlmRuntimeEvent::ToolCall { .. } => {}
            terminal => return (terminal, started.elapsed()),
        }
    }
}

fn failed_reason(event: LlmRuntimeEvent) -> LlmFailureReason {
    match event {
        LlmRuntimeEvent::Failed { reason, .. } => reason,
        other => panic!("expected a failure, got {other:?}"),
    }
}

/// The operation ended `at` seconds, within the same second: the deadline fired on time.
fn assert_ended_at(elapsed: Duration, at: u64) {
    assert!(
        elapsed >= Duration::from_secs(at) && elapsed < Duration::from_secs(at + 1),
        "ended after {elapsed:?}, expected about {at}s"
    );
}

#[tokio::test(start_paused = true)]
async fn silence_before_the_first_byte_fails_at_first_byte() {
    let (event, elapsed) =
        run_voice(upstream(Duration::ZERO, None, never), limits(10, 20, 60)).await;

    assert_eq!(failed_reason(event), LlmFailureReason::TimedOut);
    assert_ended_at(elapsed, 10);
}

#[tokio::test(start_paused = true)]
async fn activity_alone_does_not_count_as_progress() {
    let make = || activity_every(Duration::from_secs(2));
    let (event, elapsed) =
        run_voice(upstream(Duration::ZERO, None, make), limits(10, 20, 60)).await;

    assert_eq!(failed_reason(event), LlmFailureReason::TimedOut);
    assert_ended_at(elapsed, 10);
}

#[tokio::test(start_paused = true)]
async fn a_stall_after_text_fails_after_idle() {
    let (event, elapsed) = run_voice(
        upstream(Duration::ZERO, None, text_then_silence),
        limits(10, 20, 60),
    )
    .await;

    assert_eq!(failed_reason(event), LlmFailureReason::TimedOut);
    assert_ended_at(elapsed, 20);
}

#[tokio::test(start_paused = true)]
async fn steady_deltas_are_not_cut_before_max_total() {
    let (event, elapsed) = run_voice(
        upstream(Duration::ZERO, None, || {
            paced_deltas(Duration::from_secs(5), 6)
        }),
        limits(10, 10, 60),
    )
    .await;

    assert_eq!(
        event,
        LlmRuntimeEvent::Finished {
            identity: WorkerIdentity::new("session", 1, 1)
        }
    );
    assert_ended_at(elapsed, 30);
}

#[tokio::test(start_paused = true)]
async fn endless_deltas_are_cut_at_max_total() {
    let (event, elapsed) = run_voice(
        upstream(Duration::ZERO, None, || {
            paced_deltas(Duration::from_secs(5), u32::MAX)
        }),
        limits(10, 10, 26),
    )
    .await;

    assert_eq!(failed_reason(event), LlmFailureReason::TimedOut);
    assert_ended_at(elapsed, 26);
}

/// The session holds events back while its speech output is full, so a send can wait. That wait
/// is inside the operation: it ends at `max_total`, not when the session reads again.
#[tokio::test(start_paused = true)]
async fn a_session_that_stops_reading_cannot_hold_the_operation_past_max_total() {
    let (route, _session_queue) = tokio::sync::mpsc::channel(1);
    let identity = WorkerIdentity::new("session", 1, 1);
    route
        .send(LlmRuntimeEvent::Cancelled {
            identity: identity.clone(),
        })
        .await
        .expect("the queue has room for one event");
    let started = tokio::time::Instant::now();

    let terminal = tokio::time::timeout(
        Duration::from_secs(120),
        run_operation(
            upstream(Duration::ZERO, None, text_then_silence),
            identity,
            LlmRequest::text_turn("hello".into()),
            CancellationToken::new(),
            route,
            limits(10, 10, 26),
        ),
    )
    .await
    .expect("the operation ends before the test's own deadline");

    assert_eq!(failed_reason(terminal), LlmFailureReason::TimedOut);
    assert_ended_at(started.elapsed(), 26);
}

#[tokio::test(start_paused = true)]
async fn an_open_slower_than_first_byte_fails_at_first_byte() {
    let (event, elapsed) = run_voice(
        upstream(Duration::from_secs(15), None, never),
        limits(10, 20, 60),
    )
    .await;

    assert_eq!(failed_reason(event), LlmFailureReason::TimedOut);
    assert_ended_at(elapsed, 10);
}

#[tokio::test]
async fn a_stream_closed_before_finished_is_truncated() {
    let (event, _) = run_voice(
        upstream(Duration::ZERO, None, || {
            events(vec![Ok(LlmEvent::TextDelta("partial".into()))])
        }),
        limits(120, 120, 600),
    )
    .await;

    assert_eq!(failed_reason(event), LlmFailureReason::Truncated);
}

#[tokio::test]
async fn each_llm_error_maps_to_a_failure_reason_at_open_and_mid_stream() {
    use LlmFailureReason as R;
    let cases = [
        (
            LlmError::RateLimited {
                retry_after_secs: Some(3),
            },
            R::RateLimited,
            R::RateLimited,
        ),
        (LlmError::Unauthorized, R::Unauthorized, R::Unauthorized),
        (LlmError::Rejected, R::Rejected, R::Rejected),
        (
            LlmError::UnsupportedCapability("chat"),
            R::Rejected,
            R::Rejected,
        ),
        (LlmError::Transient, R::Transient, R::Transient),
        (LlmError::Timeout, R::TimedOut, R::TimedOut),
        (LlmError::Failed, R::OpenStream, R::Stream),
        (LlmError::ToolOutcomeUnknown, R::OpenStream, R::Stream),
    ];
    for (error, at_open, mid_stream) in cases {
        let opening = upstream(Duration::ZERO, Some(error.clone()), never);
        let (event, _) = run_voice(opening, limits(120, 120, 600)).await;
        assert_eq!(failed_reason(event), at_open, "{error:?} at open");

        let running = upstream(Duration::ZERO, None, {
            let error = error.clone();
            move || events(vec![Err(error.clone())])
        });
        let (event, _) = run_voice(running, limits(120, 120, 600)).await;
        assert_eq!(failed_reason(event), mid_stream, "{error:?} mid-stream");
    }
}

#[tokio::test]
async fn diagnostic_stream_closed_before_finished_is_an_error() {
    let runtime = LlmRuntime::new(
        upstream(Duration::ZERO, None, || {
            events(vec![Ok(LlmEvent::TextDelta("xin".into()))])
        }),
        2,
        Duration::from_secs(1),
    );
    let mut operation = runtime.diagnostic(LlmRequest::text_turn("hello".into()), 1024);

    assert_eq!(
        operation.execute(CancellationToken::new()).await,
        Err(ProviderDiagnosticOperationError::Failed(
            (&LlmError::Transient).into()
        )),
    );
}
