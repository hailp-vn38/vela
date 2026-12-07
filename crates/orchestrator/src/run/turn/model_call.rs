//! One model step: streamed preview events, attempt telemetry, fast retry and split guidance.
use crate::feed::Emitter;
use crate::model::FailureClass;
use crate::store::{RunRecord, SessionStore};
use crate::{
    GatewayError, ModelGateway, ModelMessage, ModelRequest, ModelResponse, ModelRole, StreamEvent,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const FAST_RETRY_BACKOFF: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];
const FAST_RETRY_MAX_WAIT: Duration = Duration::from_secs(30);
const SPLIT_OUTPUT_GUIDANCE: &str = "The previous response exceeded the single-request time \
limit. Break the remaining work into smaller steps: use tools to save intermediate results \
or reply with the next self-contained part first.";

pub(super) struct StepEnv<'a> {
    pub store: &'a SessionStore,
    pub gateway: &'a dyn ModelGateway,
    pub emitter: &'a Emitter,
    pub run: &'a RunRecord,
    pub cancel: &'a CancellationToken,
}

/// Calls the model, retrying transient failures in place before the run settles as waiting.
pub(super) async fn call(
    env: &StepEnv<'_>,
    request: &ModelRequest,
) -> Result<ModelResponse, GatewayError> {
    let max_fast = usize::from(request.limits.fast_retries).min(FAST_RETRY_BACKOFF.len());
    let mut fast_attempt = 0;
    loop {
        let step = env
            .store
            .turn_steps(&env.run.session_id, &env.run.turn_id)
            .await
            .unwrap_or(0)
            .saturating_add(1);
        let exceeded = env
            .store
            .turn_step_limit_exceeded_count(&env.run.session_id, &env.run.turn_id, step)
            .await
            .unwrap_or(0);
        let mut attempt = request.clone();
        if exceeded >= 2 {
            attempt
                .messages
                .push(ModelMessage::text(ModelRole::User, SPLIT_OUTPUT_GUIDANCE));
        }
        let error = match stream_step(env, &attempt, step).await {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        let backoff = FAST_RETRY_BACKOFF.get(fast_attempt).copied();
        let delay = match (error.classify(), backoff) {
            (FailureClass::Retryable { retry_after }, Some(base)) if fast_attempt < max_fast => {
                match retry_after {
                    Some(wait) if wait > FAST_RETRY_MAX_WAIT => None,
                    wait => Some(wait.map_or(base, |w| w.max(base))),
                }
            }
            (FailureClass::RetryOnceThenSplit, Some(base)) if fast_attempt < max_fast => {
                Some(base)
            }
            _ => None,
        };
        let Some(delay) = delay else {
            return Err(error);
        };
        fast_attempt += 1;
        tokio::select! {
            () = env.cancel.cancelled() => return Err(GatewayError::Cancelled),
            () = tokio::time::sleep(delay) => {}
        }
    }
}

async fn stream_step(
    env: &StepEnv<'_>,
    request: &ModelRequest,
    step: u32,
) -> Result<ModelResponse, GatewayError> {
    let run = env.run;
    let feed = env.emitter.feed();
    let step_id = uuid::Uuid::new_v4().to_string();
    feed.ephemeral(
        run.root_session_id(),
        &run.session_id,
        Some(&run.run_id),
        "step.started",
        serde_json::json!({"step_id":step_id}),
    );
    let started = tokio::time::Instant::now();
    let first_byte = AtomicU64::new(u64::MAX);
    let last_activity = AtomicU64::new(u64::MAX);
    let chars = AtomicU64::new(0);
    let filter = std::sync::Mutex::new(feed.delta_filter());
    let index = AtomicU64::new(0);
    let emit = |text: &str| {
        for part in crate::feed::chunks(text, feed.delta_max_bytes()) {
            feed.ephemeral(run.root_session_id(), &run.session_id, Some(&run.run_id), "text.delta", serde_json::json!({"step_id":step_id,"delta_index":index.fetch_add(1, Ordering::Relaxed),"delta":part}));
        }
    };
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX - 1);
    let sink = |event: StreamEvent| {
        let now = elapsed();
        let _ = first_byte.compare_exchange(u64::MAX, now, Ordering::Relaxed, Ordering::Relaxed);
        last_activity.store(now, Ordering::Relaxed);
        if let StreamEvent::TextDelta(text) = event {
            chars.fetch_add(text.chars().count() as u64, Ordering::Relaxed);
            let safe = filter.lock().unwrap_or_else(|p| p.into_inner()).push(&text);
            emit(&safe);
        }
    };
    let result = super::gateway::complete(env.gateway, request, env.cancel, &sink).await;
    emit(&filter.lock().unwrap_or_else(|p| p.into_inner()).flush());
    if let Ok(response) = &result {
        let now = elapsed();
        let _ = first_byte.compare_exchange(u64::MAX, now, Ordering::Relaxed, Ordering::Relaxed);
        let _ = last_activity.compare_exchange(u64::MAX, now, Ordering::Relaxed, Ordering::Relaxed);
        if chars.load(Ordering::Relaxed) == 0 {
            chars.store(response.text.chars().count() as u64, Ordering::Relaxed);
        }
    }
    let known = |v: &AtomicU64| Some(v.load(Ordering::Relaxed)).filter(|v| *v != u64::MAX);
    let outcome = result.as_ref().map_or_else(|e| e.code(), |_| "completed");
    if let Err(error) = crate::store::settle_sql(env.store.record_llm_attempt(
        &step_id,
        &run.run_id,
        step,
        known(&first_byte),
        known(&last_activity),
        chars.load(Ordering::Relaxed),
        outcome,
    ))
    .await
    {
        tracing::warn!(%error, "could not record llm attempt");
    }
    feed.ephemeral(
        run.root_session_id(),
        &run.session_id,
        Some(&run.run_id),
        "step.ended",
        match &result {
            Ok(response) => serde_json::json!({
                "step_id": step_id,
                "completed": true,
                "usage": response.usage.map(|u| serde_json::json!({
                    "input_tokens": u.input_tokens,
                    "output_tokens": u.output_tokens,
                    "total_tokens": u.total_tokens(),
                })),
            }),
            Err(error) => serde_json::json!({
                "step_id": step_id,
                "completed": false,
                "error_code": error.code(),
            }),
        },
    );
    result
}
