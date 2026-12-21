//! `/v1` takes a Background slot of the gateway model's LLM runtime. It never takes the slot kept
//! for Voice, and a `/v1` call that cannot get one is refused: 429 when a retry may succeed, 503
//! when the server can never admit `/v1` (`llm_concurrency = 1`).

use super::chat_tests::{FakeLlm, Outcome, post_chat};
use super::{Harness, create_key, insert_gateway_model, spawn_with_manager};
use crate::{
    providers::{LlmEvent, LlmProvider, llm::LlmRequest},
    services::{
        inference_api::{Caller, catalog::ApiModel},
        provider::runtime::ResourceLease,
    },
    workers::{LlmRuntime, VoiceStart, WorkerIdentity},
};
use reqwest::StatusCode;
use serde_json::Value;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const MODEL: &str = "cc/claude-test";

/// A harness whose models each have `capacity` LLM slots, sharing `global` slots when given.
async fn sized(outcomes: Vec<Outcome>, capacity: usize, global: Option<usize>) -> Harness {
    let fake = FakeLlm::new(outcomes);
    let provider: Arc<dyn LlmProvider> = fake;
    let manager = super::chat_tests::manager_sized(provider, capacity, global);
    let h = spawn_with_manager(true, Some(manager)).await;
    insert_gateway_model(&h.pool, MODEL, true, &["chat"]).await;
    insert_gateway_model(&h.pool, "cc/claude-other", true, &["chat"]).await;
    h
}

/// The model's runtime, through the same lease `/v1` takes. The lease keeps the runtime alive.
async fn runtime_of(h: &Harness, model: &ApiModel) -> (ResourceLease, Arc<LlmRuntime>) {
    let manager = h.runtime.clone().expect("runtime manager");
    let snapshot = crate::providers::gateway_model::gateway_model_snapshot(&model.row);
    let key = snapshot.key.clone();
    let lease = manager
        .acquire_gateway_until(snapshot, manager.admission_deadline())
        .await
        .expect("lease");
    let runtime = lease
        .runtimes()
        .and_then(|runtimes| runtimes.llm(&key).ok())
        .expect("LLM runtime");
    (lease, runtime)
}

/// Opens a Voice operation that holds its slot until the test cancels it. The route is kept by the
/// caller, so the operation stays pending.
fn hold_voice(runtime: &LlmRuntime, session: &str) -> (WorkerIdentity, CancellationToken) {
    let identity = WorkerIdentity::new(session, 1, 1);
    let cancellation = CancellationToken::new();
    runtime
        .start(
            identity.clone(),
            LlmRequest::text_turn("voice".into()),
            cancellation.clone(),
        )
        .expect("voice starts");
    (identity, cancellation)
}

fn turn() -> Value {
    serde_json::json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]})
}

async fn error_code(resp: reqwest::Response) -> (StatusCode, String) {
    let status = resp.status();
    let body: Value = resp.json().await.unwrap();
    (
        status,
        body["error"]["code"]
            .as_str()
            .unwrap_or("no error code")
            .to_owned(),
    )
}

#[tokio::test]
async fn a_second_v1_stream_is_refused_with_429_while_the_first_is_open() {
    let h = sized(
        vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])],
        2,
        None,
    )
    .await;
    let (key_id, secret) = create_key(&h, "machine").await;
    let model = h.api.resolve(MODEL).await.unwrap();
    let _first = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("first stream admitted");

    let (status, code) = error_code(post_chat(&h, &secret, turn()).await).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code, "rate_limited");
}

#[tokio::test]
async fn a_dropped_v1_stream_returns_its_slot() {
    let h = sized(
        vec![
            Outcome::Hang(vec![LlmEvent::TextDelta("a".into())]),
            Outcome::Events(vec![LlmEvent::TextDelta("b".into()), LlmEvent::Finished]),
        ],
        2,
        None,
    )
    .await;
    let (key_id, secret) = create_key(&h, "machine").await;
    let model = h.api.resolve(MODEL).await.unwrap();
    let first = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("first stream admitted");
    assert_eq!(
        error_code(post_chat(&h, &secret, turn()).await).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );

    // The client went away: dropping the stream releases the slot and the lease together.
    drop(first);

    assert_eq!(
        post_chat(&h, &secret, turn()).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn voice_keeps_its_reserved_slot_while_a_v1_stream_is_open() {
    let h = sized(
        vec![
            Outcome::Hang(vec![LlmEvent::TextDelta("a".into())]),
            Outcome::Hang(vec![LlmEvent::TextDelta("v".into())]),
        ],
        2,
        None,
    )
    .await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve(MODEL).await.unwrap();
    let _stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("v1 stream admitted");
    let (_lease, runtime) = runtime_of(&h, &model).await;
    let _voice_route = runtime.register_session("voice-a", 8);

    // Voice takes the slot `/v1` left free; a second Voice operation has nothing to take.
    let (_identity, _cancel) = hold_voice(&runtime, "voice-a");
    let second = runtime.start(
        WorkerIdentity::new("voice-a", 1, 2),
        LlmRequest::text_turn("again".into()),
        CancellationToken::new(),
    );
    assert!(
        second.is_err(),
        "a second Voice operation must not get a slot"
    );
}

#[tokio::test]
async fn a_running_voice_call_makes_v1_answer_429() {
    let h = sized(
        vec![Outcome::Hang(vec![LlmEvent::TextDelta("v".into())])],
        2,
        None,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let model = h.api.resolve(MODEL).await.unwrap();
    let (_lease, runtime) = runtime_of(&h, &model).await;
    let _voice_route = runtime.register_session("voice-b", 8);
    let (_identity, _cancel) = hold_voice(&runtime, "voice-b");

    let (status, code) = error_code(post_chat(&h, &secret, turn()).await).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code, "rate_limited");
}

#[tokio::test]
async fn a_voice_call_waiting_for_capacity_makes_v1_answer_429() {
    // Two Voice calls fill the quota of two, so a third Voice call waits for a slot.
    let h = sized(
        vec![Outcome::Hang(vec![LlmEvent::TextDelta("v".into())])],
        2,
        None,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let model = h.api.resolve(MODEL).await.unwrap();
    let (_lease, runtime) = runtime_of(&h, &model).await;
    let _voice_route = runtime.register_session("voice-c", 8);
    let (_first, _first_cancel) = hold_voice(&runtime, "voice-c");
    let (_second, _second_cancel) = hold_voice(&runtime, "voice-c");
    let now = std::time::Instant::now();
    let waiting = runtime.start_or_wait(
        WorkerIdentity::new("voice-c", 1, 3),
        LlmRequest::text_turn("third".into()),
        CancellationToken::new(),
        now,
        now + std::time::Duration::from_secs(5),
    );
    assert!(matches!(waiting, VoiceStart::Waiting(_)));

    let (status, code) = error_code(post_chat(&h, &secret, turn()).await).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code, "rate_limited");
}

#[tokio::test]
async fn llm_concurrency_one_answers_v1_with_503_not_429() {
    let h = sized(vec![Outcome::Events(vec![LlmEvent::Finished])], 1, None).await;
    let (_, secret) = create_key(&h, "machine").await;

    let (status, code) = error_code(post_chat(&h, &secret, turn()).await).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code, "model_unavailable");
}

#[tokio::test]
async fn two_gateway_models_share_the_server_wide_llm_quota() {
    let h = sized(
        vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])],
        2,
        Some(2),
    )
    .await;
    let (key_id, secret) = create_key(&h, "machine").await;
    let first_model = h.api.resolve(MODEL).await.unwrap();
    let _first = h
        .api
        .run(
            &Caller { key_id },
            &first_model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("stream on the first model admitted");

    let other = serde_json::json!({
        "model": "cc/claude-other",
        "messages": [{"role": "user", "content": "hi"}],
    });
    let (status, code) = error_code(post_chat(&h, &secret, other).await).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code, "rate_limited");
}

#[tokio::test]
async fn an_account_that_needs_reauth_answers_503_model_unavailable() {
    let h = sized(
        vec![Outcome::FailBefore(
            crate::providers::LlmError::Unauthorized,
        )],
        2,
        None,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let (status, code) = error_code(post_chat(&h, &secret, turn()).await).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code, "model_unavailable");
}

#[tokio::test]
async fn an_upstream_rate_limit_answers_429_with_retry_after() {
    let h = sized(
        vec![Outcome::FailBefore(
            crate::providers::LlmError::RateLimited {
                retry_after_secs: Some(30),
            },
        )],
        2,
        None,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, turn()).await;

    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()["retry-after"], "30");
}

/// A pool whose every account is cooling down fails the call with `CoolingDown`; the provider
/// reports it as `RateLimited`, and `/v1` answers 429 with the cooldown as `Retry-After`.
#[tokio::test]
async fn a_pool_in_cooldown_answers_v1_429_with_retry_after() {
    use ::llm_gateway::{GatewayCallError, GatewayCallErrorKind, NoLease};
    let cooldown = GatewayCallError {
        kind: GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
            retry_after_secs: Some(42),
        }),
        account_key: None,
        detail: None,
    };
    let h = sized(vec![Outcome::FailBefore(cooldown.into())], 2, None).await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, turn()).await;

    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers()["retry-after"], "42");
    assert_eq!(error_code(resp).await.1, "rate_limited");
}
