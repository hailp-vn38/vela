//! The Request Limits of a gateway row bound one `/v1` call (ADR 0132): `first_byte` until the first
//! event, `idle` after each event, `max_total` from the start. A cut ends the stream with `Timeout`.

use super::chat_tests::{FakeLlm, Outcome};
use super::{Harness, create_key, spawn_with_manager};
use crate::{
    providers::{
        LlmError, LlmEvent, LlmProvider,
        llm::{LlmEventStream, LlmRequest},
    },
    services::inference_api::{Caller, catalog::ApiModel},
};
use futures_util::{StreamExt, stream};
use llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;

const MODEL: &str = "cc/claude-test";

/// Limits of the model's row, in milliseconds.
#[derive(Clone, Copy)]
struct Limits {
    first_byte_ms: u32,
    idle_ms: u32,
    max_total_ms: u32,
}

/// A harness whose one model answers through `provider` under `limits`.
async fn harness(provider: Arc<dyn LlmProvider>, limits: Limits) -> (Harness, ApiModel) {
    let h = spawn_with_manager(
        true,
        Some(super::chat_tests::manager_sized(provider, 2, None)),
    )
    .await;
    let mut settings = GatewayModelSettings::new(ModelRef::parse(MODEL).unwrap(), MODEL.to_owned());
    settings.first_byte_ms = Some(limits.first_byte_ms);
    settings.idle_ms = Some(limits.idle_ms);
    settings.max_total_ms = Some(limits.max_total_ms);
    GatewayModels::new(Some(h.pool.clone()))
        .create(settings)
        .await
        .unwrap();
    let model = h.api.resolve(MODEL).await.unwrap();
    (h, model)
}

/// A scripted upstream, as the other `/v1` tests use.
async fn scripted(outcomes: Vec<Outcome>, limits: Limits) -> (Harness, ApiModel) {
    let provider: Arc<dyn LlmProvider> = FakeLlm::new(outcomes);
    harness(provider, limits).await
}

async fn caller(h: &Harness) -> Caller {
    let (key_id, _) = create_key(h, "machine").await;
    Caller { key_id }
}

/// Emits `Activity` every `every`, forever: alive, but never text.
struct Chatty {
    every: Duration,
}

#[async_trait::async_trait]
impl LlmProvider for Chatty {
    fn supports_tools(&self) -> bool {
        false
    }

    fn adapter(&self) -> &'static str {
        "test"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        let every = self.every;
        Ok(Box::pin(stream::unfold((), move |()| async move {
            tokio::time::sleep(every).await;
            Some((Ok(LlmEvent::Activity), ()))
        })))
    }
}

#[tokio::test]
async fn a_provider_silent_past_first_byte_is_cut_with_a_timeout() {
    let (h, model) = scripted(
        vec![Outcome::Hang(vec![])],
        Limits {
            first_byte_ms: 1_000,
            idle_ms: 60_000,
            max_total_ms: 60_000,
        },
    )
    .await;
    let mut stream = h
        .api
        .run(
            &caller(&h).await,
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("admitted");

    let started = Instant::now();
    let item = stream.next().await.expect("the stream reports the cut");

    assert_eq!(item, Err(LlmError::Timeout));
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(900),
        "cut too early: {waited:?}"
    );
    assert!(waited < Duration::from_secs(5), "cut too late: {waited:?}");
}

#[tokio::test]
async fn a_provider_that_stops_after_its_first_event_is_cut_after_idle() {
    let (h, model) = scripted(
        vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])],
        Limits {
            first_byte_ms: 60_000,
            idle_ms: 1_000,
            max_total_ms: 60_000,
        },
    )
    .await;
    let mut stream = h
        .api
        .run(
            &caller(&h).await,
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("admitted");
    assert_eq!(
        stream.next().await.unwrap().unwrap(),
        LlmEvent::TextDelta("a".into())
    );

    let started = Instant::now();
    let item = stream.next().await.expect("the stream reports the cut");

    assert_eq!(item, Err(LlmError::Timeout));
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(900),
        "cut too early: {waited:?}"
    );
    assert!(waited < Duration::from_secs(5), "cut too late: {waited:?}");
}

#[tokio::test]
async fn activity_resets_idle_but_max_total_still_cuts_the_call() {
    // `Activity` every 300 ms is inside `idle` (1 s), so only `max_total` (2.5 s) can end it.
    let provider: Arc<dyn LlmProvider> = Arc::new(Chatty {
        every: Duration::from_millis(300),
    });
    let (h, model) = harness(
        provider,
        Limits {
            first_byte_ms: 1_000,
            idle_ms: 1_000,
            max_total_ms: 2_500,
        },
    )
    .await;
    let mut stream = h
        .api
        .run(
            &caller(&h).await,
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .expect("admitted");

    let started = Instant::now();
    let mut activity = 0;
    let end = loop {
        match stream.next().await {
            Some(Ok(LlmEvent::Activity)) => activity += 1,
            other => break other,
        }
    };

    assert_eq!(end, Some(Err(LlmError::Timeout)));
    assert!(activity >= 3, "activity should have flowed: {activity}");
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(2_000),
        "cut too early: {waited:?}"
    );
    assert!(waited < Duration::from_secs(6), "cut too late: {waited:?}");
}
