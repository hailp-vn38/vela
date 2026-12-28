//! `POST /v1/chat/completions` through a fake provider behind the real runtime manager, with
//! real SQLite and real HTTP. Seam 2 (`InferenceApi::run`) and seam 3 (HTTP) live here.

use super::{Harness, create_key, insert_gateway_model, spawn, spawn_with};
use crate::{
    database::DesiredProvider,
    lifecycle::AdmissionGate,
    providers::{
        LlmError, LlmEvent, LlmProvider, RuntimeCatalog,
        llm::{LlmEventStream, LlmRequest, TokenUsage, ToolCall},
    },
    services::{
        inference_api::{Caller, InferenceError},
        provider_runtime::{
            PreparedRuntime, ProviderRuntimeManager, RuntimeError, RuntimeLimits,
            RuntimeMaterializer, RuntimeResource,
        },
    },
    workers::{LlmRuntime, ProviderRuntimeAdmission},
};
use futures_util::{Stream, StreamExt};
use orchestrator::RequestLimits;
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

/// What one upstream call does, in call order.
#[derive(Clone)]
pub(super) enum Outcome {
    Events(Vec<LlmEvent>),
    /// `stream()` itself fails, before any event.
    FailBefore(LlmError),
    /// Yields the events, then fails.
    FailAfter(Vec<LlmEvent>, LlmError),
    /// Yields the events, then never ends, like a client that is waiting.
    Hang(Vec<LlmEvent>),
}

pub(super) struct FakeLlm {
    outcomes: Mutex<VecDeque<Outcome>>,
    pub(super) requests: Mutex<Vec<LlmRequest>>,
    /// Set when the upstream stream is dropped.
    pub(super) dropped: Arc<AtomicBool>,
}

impl FakeLlm {
    pub(super) fn new(outcomes: Vec<Outcome>) -> Arc<Self> {
        Arc::new(Self {
            outcomes: Mutex::new(outcomes.into()),
            requests: Mutex::new(Vec::new()),
            dropped: Arc::new(AtomicBool::new(false)),
        })
    }
}

#[async_trait::async_trait]
impl LlmProvider for FakeLlm {
    fn supports_tools(&self) -> bool {
        true
    }

    fn adapter(&self) -> &'static str {
        "test"
    }

    async fn stream(&self, request: LlmRequest) -> Result<LlmEventStream, LlmError> {
        self.requests.lock().unwrap().push(request);
        let outcome = self
            .outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Outcome::Events(vec![LlmEvent::Finished]));
        let (events, tail, hang) = match outcome {
            Outcome::FailBefore(error) => return Err(error),
            Outcome::Events(events) => (events, None, false),
            Outcome::FailAfter(events, error) => (events, Some(error), false),
            Outcome::Hang(events) => (events, None, true),
        };
        let mut queue: VecDeque<Result<LlmEvent, LlmError>> = events.into_iter().map(Ok).collect();
        if let Some(error) = tail {
            queue.push_back(Err(error));
        }
        Ok(Box::pin(Scripted {
            queue,
            hang,
            dropped: Arc::clone(&self.dropped),
        }))
    }
}

struct Scripted {
    queue: VecDeque<Result<LlmEvent, LlmError>>,
    hang: bool,
    dropped: Arc<AtomicBool>,
}

impl Stream for Scripted {
    type Item = Result<LlmEvent, LlmError>;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(item) = self.queue.pop_front() {
            return Poll::Ready(Some(item));
        }
        if self.hang {
            Poll::Pending
        } else {
            Poll::Ready(None)
        }
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

pub(super) struct ScriptedResource(pub(super) Option<RuntimeCatalog>);

impl RuntimeResource for ScriptedResource {
    fn unload(&self) -> bool {
        true
    }

    fn runtimes(&self) -> Option<RuntimeCatalog> {
        self.0.clone()
    }
}

/// Builds every model's runtime over one fake provider, admitted against the manager's quota.
/// `capacity` is the model's `llm_concurrency`; `global` is the process-wide LLM quota, if any.
struct FakeMaterializer {
    provider: Arc<dyn LlmProvider>,
    capacity: usize,
    global: Option<usize>,
}

impl RuntimeMaterializer for FakeMaterializer {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<crate::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(crate::services::provider_runtime::RuntimePlan {
            global_capacity: self.global,
            ..crate::services::provider_runtime::RuntimePlan::isolated(
                crate::services::provider_runtime::MemoryProfile::configured(1),
                self.capacity,
            )
        })
    }

    fn build(
        &self,
        snapshot: &DesiredProvider,
        _: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        _: Option<&dyn crate::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        let mut runtimes = RuntimeCatalog::default();
        runtimes.llm.insert(
            snapshot.key.clone(),
            Arc::new(LlmRuntime::new_with_limits(
                Arc::clone(&self.provider),
                quota,
                RequestLimits::uniform(Duration::from_secs(60)),
            )),
        );
        Ok(Arc::new(ScriptedResource(Some(runtimes))))
    }
}

pub(super) fn manager(provider: Arc<dyn LlmProvider>) -> Arc<ProviderRuntimeManager> {
    manager_sized(provider, 2, None)
}

/// A manager whose models have `capacity` slots each (`limits.llm_concurrency`), and whose
/// models share `global` slots when given.
pub(super) fn manager_sized(
    provider: Arc<dyn LlmProvider>,
    capacity: usize,
    global: Option<usize>,
) -> Arc<ProviderRuntimeManager> {
    manager_with(Arc::new(FakeMaterializer {
        provider,
        capacity,
        global,
    }))
}

pub(super) fn manager_with(
    materializer: Arc<dyn RuntimeMaterializer>,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 0,
            max_waiters: 8,
            max_resident_bytes: Some(8),
            max_resources: 8,
            max_version_entries: 16,
            admission_timeout_ms: 1_000,
            failure_cooldown_ms: 10,
            idle_ttl_ms: 60_000,
        },
        materializer,
        AdmissionGate::open(),
        Arc::new(crate::services::provider::runtime::FixedMemoryProbe::large()),
    )
    .unwrap()
}

/// One gateway model `cc/claude-test` answering through `outcomes`.
pub(super) async fn harness_with(outcomes: Vec<Outcome>) -> (Harness, Arc<FakeLlm>) {
    let fake = FakeLlm::new(outcomes);
    let provider: Arc<dyn LlmProvider> = fake.clone();
    let h = spawn_with(true, Some(provider)).await;
    insert_gateway_model(&h.pool, "cc/claude-test", true, &["chat"]).await;
    (h, fake)
}

pub(super) fn usage(input: u64, output: u64) -> LlmEvent {
    LlmEvent::Usage(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })
}

/// `(model_id, requests, failures, unknown_usage, input_tokens)` summed over keys.
pub(super) async fn usage_totals(pool: &sqlx::SqlitePool) -> Vec<(String, i64, i64, i64, i64)> {
    sqlx::query_as(
        "SELECT model_id, SUM(requests), SUM(failures), SUM(unknown_usage), SUM(input_tokens) \
         FROM inference_api_usage_hourly GROUP BY model_id ORDER BY model_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

pub(super) async fn post_chat(h: &Harness, secret: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/v1/chat/completions", h.root))
        .bearer_auth(secret)
        .json(&body)
        .send()
        .await
        .unwrap()
}

fn user_turn(text: &str) -> Value {
    json!({"model": "cc/claude-test", "messages": [{"role": "user", "content": text}]})
}

/// Frames of an SSE body, each `data:` payload in order.
pub(super) fn sse_payloads(body: &str) -> Vec<String> {
    body.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn c1_dropping_the_stream_returns_the_gateway_model_lease() {
    let (h, _fake) = harness_with(vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])]).await;
    let runtime = h.runtime.clone().unwrap();
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();
    let mut stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .unwrap();
    stream.next().await.unwrap().unwrap();

    assert_eq!(runtime.accounting().active_leases, 1);
    drop(stream);
    assert_eq!(runtime.accounting().active_leases, 0);
}

#[tokio::test]
async fn c1_upstream_stream_is_dropped_with_the_inference_stream() {
    let (h, fake) = harness_with(vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])]).await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();
    let mut stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .unwrap();

    assert_eq!(
        stream.next().await.unwrap().unwrap(),
        LlmEvent::TextDelta("a".into())
    );
    assert!(!fake.dropped.load(Ordering::SeqCst));
    drop(stream);
    assert!(fake.dropped.load(Ordering::SeqCst));
}

#[tokio::test]
async fn c2_usage_recorded_once_on_success() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("a".into()),
        usage(7, 3),
        LlmEvent::Finished,
    ])])
    .await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();
    let mut stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }
    drop(stream);

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("cc/claude-test".into(), 1, 0, 0, 7)]
    );
}

#[tokio::test]
async fn c2_usage_recorded_once_on_client_disconnect() {
    let (h, _fake) = harness_with(vec![Outcome::Hang(vec![LlmEvent::TextDelta("a".into())])]).await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();
    let mut stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .unwrap();
    stream.next().await.unwrap().unwrap();
    drop(stream);

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("cc/claude-test".into(), 1, 1, 0, 0)]
    );
}

#[tokio::test]
async fn c2_usage_recorded_once_when_upstream_fails_before_first_event() {
    let (h, _fake) = harness_with(vec![Outcome::FailBefore(LlmError::Failed)]).await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();

    let started = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await;
    assert!(started.is_err());

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("cc/claude-test".into(), 1, 1, 0, 0)]
    );
}

#[tokio::test]
async fn c2_missing_upstream_usage_is_unknown_not_zero() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("a".into()),
        LlmEvent::Finished,
    ])])
    .await;
    let (key_id, _) = create_key(&h, "machine").await;
    let model = h.api.resolve("cc/claude-test").await.unwrap();
    let mut stream = h
        .api
        .run(
            &Caller { key_id },
            &model,
            LlmRequest::text_turn("hi".into()),
        )
        .await
        .unwrap();
    while let Some(item) = stream.next().await {
        item.unwrap();
    }
    drop(stream);

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("cc/claude-test".into(), 1, 0, 1, 0)]
    );
}

#[tokio::test]
async fn chat_non_stream_answers_with_chat_completion_and_counts_usage_once() {
    let (h, fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("Hello".into()),
        usage(7, 3),
        LlmEvent::Finished,
    ])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, user_turn("hi")).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("x-request-id").is_some());
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["model"], "cc/claude-test");
    assert_eq!(body["choices"][0]["message"]["content"], "Hello");
    assert_eq!(body["choices"][0]["finish_reason"], "stop");
    assert_eq!(body["usage"]["total_tokens"], 10);
    assert_eq!(
        fake.requests.lock().unwrap()[0].usage_source,
        crate::providers::llm::UsageSource::InferenceApi
    );

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("cc/claude-test".into(), 1, 0, 0, 7)]
    );
}

#[tokio::test]
async fn chat_tool_call_round_trip_sends_the_tool_result_back() {
    let call = ToolCall {
        id: "call_1".into(),
        name: "get_weather".into(),
        arguments: json!({"city": "Hanoi"}),
        signature: None,
    };
    let (h, fake) = harness_with(vec![
        Outcome::Events(vec![LlmEvent::ToolCall(call.clone()), LlmEvent::Finished]),
        Outcome::Events(vec![
            LlmEvent::TextDelta("Sunny".into()),
            LlmEvent::Finished,
        ]),
    ])
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let weather_tool = json!({"type": "function", "function": {
        "name": "get_weather",
        "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}
    }});

    let first = post_chat(
        &h,
        &secret,
        json!({
            "model": "cc/claude-test",
            "messages": [{"role": "user", "content": "weather?"}],
            "tools": [weather_tool],
        }),
    )
    .await;
    let first: Value = first.json().await.unwrap();
    assert_eq!(first["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(
        first["choices"][0]["message"]["tool_calls"][0]["id"],
        "call_1"
    );

    let second = post_chat(&h, &secret, json!({
        "model": "cc/claude-test",
        "messages": [
            {"role": "user", "content": "weather?"},
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": "call_1", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Hanoi\"}"}}
            ]},
            {"role": "tool", "tool_call_id": "call_1", "content": "sunny"}
        ],
    }))
    .await;
    let second: Value = second.json().await.unwrap();
    assert_eq!(second["choices"][0]["message"]["content"], "Sunny");

    let requests = fake.requests.lock().unwrap();
    assert_eq!(requests[0].tools[0].name, "get_weather");
    assert!(
        requests[1]
            .messages
            .contains(&crate::providers::llm::ChatMessage::AssistantToolCalls {
                calls: vec![call],
            })
    );
    assert!(
        requests[1]
            .messages
            .contains(&crate::providers::llm::ChatMessage::ToolResult {
                tool_call_id: "call_1".into(),
                content: "sunny".into(),
            })
    );
}

#[tokio::test]
async fn chat_stream_sse_parses_chunks_and_ends_with_done() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("Hel".into()),
        LlmEvent::TextDelta("lo".into()),
        LlmEvent::Finished,
    ])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(
        &h,
        &secret,
        json!({
            "model": "cc/claude-test",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let payloads = sse_payloads(&resp.text().await.unwrap());

    assert_eq!(payloads.last().unwrap(), "[DONE]");
    let text: String = payloads[..payloads.len() - 1]
        .iter()
        .map(|payload| serde_json::from_str::<Value>(payload).unwrap())
        .filter_map(|chunk| {
            chunk["choices"][0]["delta"]["content"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(text, "Hello");
}

#[tokio::test]
async fn c3_failure_before_first_event_is_http_status_with_openai_error() {
    let (h, _fake) = harness_with(vec![
        Outcome::FailBefore(LlmError::RateLimited {
            retry_after_secs: Some(7),
        }),
        Outcome::FailBefore(LlmError::Failed),
        Outcome::FailBefore(LlmError::Rejected),
    ])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let limited = post_chat(&h, &secret, user_turn("a")).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.headers().get("retry-after").unwrap(), "7");
    let body: Value = limited.json().await.unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");
    assert_eq!(body["error"]["type"], "rate_limit_error");

    let upstream = post_chat(&h, &secret, user_turn("b")).await;
    assert_eq!(upstream.status(), StatusCode::BAD_GATEWAY);
    let body: Value = upstream.json().await.unwrap();
    assert_eq!(body["error"]["code"], "upstream_error");

    let rejected = post_chat(&h, &secret, user_turn("c")).await;
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = rejected.json().await.unwrap();
    assert_eq!(body["error"]["code"], "model_unavailable");
}

#[tokio::test]
async fn c3_failure_after_first_event_keeps_status_200_and_reports_in_stream() {
    let (h, _fake) = harness_with(vec![Outcome::FailAfter(
        vec![LlmEvent::TextDelta("partial".into())],
        LlmError::Transient,
    )])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(
        &h,
        &secret,
        json!({
            "model": "cc/claude-test",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let payloads = sse_payloads(&resp.text().await.unwrap());

    let error: Value = serde_json::from_str(&payloads[payloads.len() - 2]).unwrap();
    assert_eq!(error["error"]["code"], "upstream_error");
    assert_eq!(payloads.last().unwrap(), "[DONE]");
}

#[tokio::test]
async fn chat_image_part_is_400_unsupported_content_without_calling_upstream() {
    let (h, fake) = harness_with(vec![]).await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(
        &h,
        &secret,
        json!({
            "model": "cc/claude-test",
            "messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": "https://example.test/a.png"}}
            ]}],
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unsupported_content");
    assert!(fake.requests.lock().unwrap().is_empty());
}

/// Holds the build of one model until released, so a second model finds the only loader slot taken.
struct GatedMaterializer {
    inner: FakeMaterializer,
    gated_key: &'static str,
    started: Arc<AtomicBool>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl RuntimeMaterializer for GatedMaterializer {
    fn plan(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<crate::services::provider_runtime::RuntimePlan, RuntimeError> {
        self.inner.plan(snapshot)
    }

    fn build(
        &self,
        snapshot: &DesiredProvider,
        prepared: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        secrets: Option<&dyn crate::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        if snapshot.key == self.gated_key {
            self.started.store(true, Ordering::SeqCst);
            let (lock, cvar) = &*self.release;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = cvar.wait(released).unwrap();
            }
        }
        self.inner.build(snapshot, prepared, quota, secrets)
    }
}

/// Releases the gated build when dropped, so a failed assertion cannot leave it blocked.
struct Release(Arc<(Mutex<bool>, Condvar)>);

impl Drop for Release {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.0;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn c1_busy_gateway_model_is_rate_limited() {
    let fake = FakeLlm::new(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("a".into()),
        LlmEvent::Finished,
    ])]);
    let provider: Arc<dyn LlmProvider> = fake.clone();
    let started = Arc::new(AtomicBool::new(false));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let gated = GatedMaterializer {
        inner: FakeMaterializer {
            provider,
            capacity: 2,
            global: None,
        },
        gated_key: "gateway:cc/busy-a",
        started: Arc::clone(&started),
        release: Arc::clone(&release),
    };
    let h = spawn(true).await;
    h.api.attach_runtime(manager_with(Arc::new(gated)));
    insert_gateway_model(&h.pool, "cc/busy-a", true, &["chat"]).await;
    insert_gateway_model(&h.pool, "cc/busy-b", true, &["chat"]).await;
    let (key_id, _) = create_key(&h, "machine").await;
    let caller = Caller { key_id };
    let busy_a = h.api.resolve("cc/busy-a").await.unwrap();
    let model_b = h.api.resolve("cc/busy-b").await.unwrap();
    let _release = Release(Arc::clone(&release));

    // Model A's build holds the only loader slot until it is released.
    let api = Arc::clone(&h.api);
    let caller_a = Caller { key_id };
    let building = tokio::spawn(async move {
        api.run(&caller_a, &busy_a, LlmRequest::text_turn("hi".into()))
            .await
    });
    while !started.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let busy = h
        .api
        .run(&caller, &model_b, LlmRequest::text_turn("hi".into()))
        .await;
    assert!(
        matches!(busy, Err(InferenceError::RateLimited { .. })),
        "busy call answered {:?}",
        busy.err()
    );

    drop(_release);
    let mut stream = building.await.unwrap().unwrap();
    assert_eq!(
        stream.next().await.unwrap().unwrap(),
        LlmEvent::TextDelta("a".into())
    );
}

#[tokio::test]
async fn g2_every_spelling_of_a_model_calls_the_same_gateway_model() {
    let fake = FakeLlm::new(
        (0..4)
            .map(|_| Outcome::Events(vec![LlmEvent::TextDelta("a".into()), LlmEvent::Finished]))
            .collect(),
    );
    let provider: Arc<dyn LlmProvider> = fake.clone();
    let h = spawn_with(true, Some(provider)).await;
    insert_gateway_model(&h.pool, "cx/gpt-6-luna", true, &["chat"]).await;
    sqlx::query(
        "INSERT INTO inference_api_aliases (alias, model_ref, created_at) \
         VALUES ('luna', 'cx/gpt-6-luna', 1)",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let (_, secret) = create_key(&h, "machine").await;

    for requested in [
        "cx/gpt-6-luna",
        "openai_codex/gpt-6-luna",
        "CX/gpt-6-luna",
        "luna",
    ] {
        let resp = post_chat(
            &h,
            &secret,
            json!({"model": requested, "messages": [{"role": "user", "content": "hi"}]}),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK, "{requested}");
    }
    assert_eq!(fake.requests.lock().unwrap().len(), 4);
}
