//! Persist gateway failures and waiting states.
use crate::feed::Emitter;
use crate::store::{RunRecord, SessionStore};
use crate::types::RunStatus;

pub(super) async fn terminal(
    store: &SessionStore,
    emitter: &Emitter,
    run: &RunRecord,
    status: RunStatus,
    code: &str,
    message: &str,
) {
    // `settle_sql` keeps a paused test clock from racing the database thread while shutting down.
    crate::store::settle_sql(async {
        if let Ok(true) = store
            .finish_run_without_final(&run.run_id, status, code, message)
            .await
        {
            emitter.run_terminal(&run.run_id, status, Some(code)).await;
        }
    })
    .await;
}

pub(super) async fn gateway_failure(
    store: &SessionStore,
    emitter: &Emitter,
    run: &RunRecord,
    error: crate::GatewayError,
    max_attempts: u32,
) {
    use crate::model::FailureClass;
    let code = error.code();
    match error.classify() {
        FailureClass::Retryable { .. } | FailureClass::RetryOnceThenSplit => {
            let streak = store
                .attempts_without_progress(&run.session_id, &run.turn_id, run.resume_attempt)
                .await
                .unwrap_or(run.resume_attempt.saturating_add(1));
            if streak > max_attempts {
                terminal(
                    store,
                    emitter,
                    run,
                    RunStatus::Failed,
                    crate::store::CODE_EXHAUSTED,
                    error.message(),
                )
                .await;
                return;
            }
            let backoff = [60_u64, 300, 900, 1800][streak.saturating_sub(1).min(3) as usize];
            let delay = match error.classify() {
                FailureClass::Retryable {
                    retry_after: Some(delay),
                } => delay.as_secs().max(backoff),
                _ => backoff,
            };
            let next = store
                .now_secs()
                .saturating_add(crate::store::saturating_i64(delay));
            if let Ok(true) = store
                .suspend_run(
                    &run.run_id,
                    RunStatus::WaitingRetry,
                    code,
                    error.message(),
                    code,
                    Some(next),
                )
                .await
            {
                emitter
                    .run_waiting(&run.run_id, RunStatus::WaitingRetry, code, code, Some(next))
                    .await;
            }
        }
        FailureClass::NeedsUser => {
            if let Ok(true) = store
                .suspend_run(
                    &run.run_id,
                    RunStatus::WaitingUser,
                    code,
                    error.message(),
                    code,
                    None,
                )
                .await
            {
                emitter
                    .run_waiting(&run.run_id, RunStatus::WaitingUser, code, code, None)
                    .await;
            }
        }
        FailureClass::Permanent => {
            terminal(
                store,
                emitter,
                run,
                RunStatus::Failed,
                code,
                error.message(),
            )
            .await
        }
        FailureClass::Cancelled => {
            terminal(
                store,
                emitter,
                run,
                RunStatus::Cancelled,
                code,
                error.message(),
            )
            .await
        }
    }
}

/// Ends a run whose token was cancelled: shutdown interrupts it (recoverable), a user cancel is final.
pub(super) async fn stopped(
    store: &SessionStore,
    emitter: &Emitter,
    run: &RunRecord,
    shutdown: &tokio_util::sync::CancellationToken,
) {
    if shutdown.is_cancelled() {
        terminal(
            store,
            emitter,
            run,
            RunStatus::Interrupted,
            "SHUTTING_DOWN",
            "the run was interrupted by shutdown",
        )
        .await;
    } else {
        terminal(
            store,
            emitter,
            run,
            RunStatus::Cancelled,
            "CANCELLED",
            "the run was cancelled",
        )
        .await;
    }
}
