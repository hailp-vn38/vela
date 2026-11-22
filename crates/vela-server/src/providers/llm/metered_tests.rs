use super::*;
use crate::{
    config::DatabaseConfig,
    database::Database,
    providers::llm::{ChatMessage, ToolDefinition, UsageSource},
    services::llm_usage::{UsageBucket, UsageFilter},
};

struct FakeProvider {
    events: Vec<Result<LlmEvent, LlmError>>,
    stream_error: Option<LlmError>,
    complete: Result<String, LlmError>,
}

#[async_trait::async_trait]
impl LlmProvider for FakeProvider {
    fn supports_tools(&self) -> bool {
        true
    }

    fn adapter(&self) -> &'static str {
        "metered-test"
    }

    fn capability_tags(&self) -> &[LlmCapabilityTag] {
        const TAGS: &[LlmCapabilityTag] = &[LlmCapabilityTag::Chat, LlmCapabilityTag::Vision];
        TAGS
    }

    fn complete(&self, _: &LlmRequest) -> Result<String, LlmError> {
        self.complete.clone()
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        if let Some(error) = &self.stream_error {
            return Err(error.clone());
        }
        Ok(Box::pin(stream::iter(self.events.clone())))
    }
}

fn fake(events: Vec<Result<LlmEvent, LlmError>>) -> FakeProvider {
    FakeProvider {
        events,
        stream_error: None,
        complete: Ok("complete".into()),
    }
}

async fn setup() -> (Arc<LlmUsageLedger>, MeteringDeps) {
    let database = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("open test database");
    let ledger = Arc::new(LlmUsageLedger::new(database));
    (ledger.clone(), MeteringDeps::new(ledger))
}

fn request(source: UsageSource) -> LlmRequest {
    LlmRequest {
        messages: vec![ChatMessage::User {
            content: "hello".into(),
        }],
        tools: Vec::<ToolDefinition>::new(),
        generation: None,
        usage_source: source,
    }
}

fn metered(inner: Arc<dyn LlmProvider>, deps: &MeteringDeps) -> MeteredLlm {
    MeteredLlm::new(
        inner,
        ProviderRef::parse("config:llm:metered_test", Some("llm")).unwrap(),
        None,
        Arc::<str>::from("gpt-test"),
        deps.clone(),
    )
}

async fn totals(ledger: &LlmUsageLedger) -> crate::database::llm_usage::UsageCounts {
    ledger
        .query(UsageFilter {
            since: 0,
            until: i64::MAX,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .unwrap()
        .totals
}

#[tokio::test]
async fn metered_llm_forwards_usage_event_and_records_it_once() {
    let (ledger, deps) = setup().await;
    let usage = TokenUsage {
        input_tokens: 45,
        output_tokens: 19,
        cached_input_tokens: Some(8),
        reasoning_tokens: Some(3),
    };
    let provider = Arc::new(fake(vec![
        Ok(LlmEvent::TextDelta("answer".into())),
        Ok(LlmEvent::Usage(usage.clone())),
        Ok(LlmEvent::Finished),
    ]));
    let metered = metered(provider, &deps);

    let events: Vec<_> = metered
        .stream(request(UsageSource::Voice))
        .await
        .unwrap()
        .collect()
        .await;

    assert_eq!(events[1], Ok(LlmEvent::Usage(usage)));
    let totals = totals(&ledger).await;
    assert_eq!(totals.requests, 1);
    assert_eq!(totals.input_tokens, 45);
    assert_eq!(totals.output_tokens, 19);
    assert_eq!(totals.cached_input_tokens, 8);
    assert_eq!(totals.reasoning_tokens, 3);
}

#[tokio::test]
async fn metered_llm_records_success_without_usage_as_unknown() {
    let (ledger, deps) = setup().await;
    let metered = metered(Arc::new(fake(vec![Ok(LlmEvent::Finished)])), &deps);
    let _: Vec<_> = metered
        .stream(request(UsageSource::Memory))
        .await
        .unwrap()
        .collect()
        .await;

    let totals = totals(&ledger).await;
    assert_eq!(totals.requests, 1);
    assert_eq!(totals.usage_unknown, 1);
}

#[tokio::test]
async fn metered_llm_records_stream_failure_once() {
    let (ledger, deps) = setup().await;
    let metered = metered(Arc::new(fake(vec![Err(LlmError::Unauthorized)])), &deps);
    let mut stream = metered
        .stream(request(UsageSource::Diagnostic))
        .await
        .unwrap();
    assert_eq!(stream.next().await, Some(Err(LlmError::Unauthorized)));
    let totals = totals(&ledger).await;
    assert_eq!(totals.requests, 1);
    assert_eq!(totals.failed_requests, 1);
}

#[tokio::test]
async fn provider_health_metered_llm_reports_success_and_classified_provider_failure() {
    let database = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .unwrap();
    let ledger = Arc::new(LlmUsageLedger::new(database));
    let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed_by_callback = Arc::clone(&observed);
    let observer: Arc<dyn LlmOutcomeObserver> =
        Arc::new(move |provider: &ProviderRef, signal: HealthSignal| {
            observed_by_callback
                .lock()
                .unwrap()
                .push((provider.public_key(), signal.kind));
        });
    let deps = MeteringDeps::with_observer(ledger, observer);

    let success = metered(Arc::new(fake(vec![Ok(LlmEvent::Finished)])), &deps);
    let _: Vec<_> = success
        .stream(request(UsageSource::Voice))
        .await
        .unwrap()
        .collect()
        .await;
    let failure = metered(Arc::new(fake(vec![Err(LlmError::Unauthorized)])), &deps);
    let mut stream = failure.stream(request(UsageSource::Voice)).await.unwrap();
    assert_eq!(stream.next().await, Some(Err(LlmError::Unauthorized)));

    assert_eq!(
        *observed.lock().unwrap(),
        vec![
            ("config:llm:metered_test".into(), HealthSignalKind::Success),
            (
                "config:llm:metered_test".into(),
                HealthSignalKind::Unauthorized
            ),
        ]
    );
}

#[tokio::test]
async fn metered_llm_drop_before_terminal_event_counts_request_without_health_signal() {
    let (ledger, deps) = setup().await;
    let provider = FakeProvider {
        events: Vec::new(),
        stream_error: None,
        complete: Ok("complete".into()),
    };
    let inner = Arc::new(PendingProvider { inner: provider });
    let metered = metered(inner, &deps);
    let mut stream = metered.stream(request(UsageSource::Voice)).await.unwrap();
    assert_eq!(stream.next().await, Some(Ok(LlmEvent::Activity)));
    drop(stream);

    let totals = totals(&ledger).await;
    assert_eq!(totals.requests, 1);
    assert_eq!(totals.usage_unknown, 0);
    assert_eq!(totals.failed_requests, 0);
}

#[tokio::test]
async fn metered_llm_invoke_counts_request_without_marking_usage_unknown() {
    let (ledger, deps) = setup().await;
    let metered = metered(Arc::new(fake(Vec::new())), &deps);
    let output = metered
        .invoke(LlmOperation::Chat {
            request: request(UsageSource::WikiChat),
            reasoning: false,
        })
        .await
        .unwrap();
    assert_eq!(output, LlmOutput::Text("complete".into()));
    let totals = totals(&ledger).await;
    assert_eq!(totals.requests, 1);
    assert_eq!(
        totals.usage_unknown, 0,
        "non-streaming has no usage channel"
    );
}

#[tokio::test]
async fn metered_llm_delegates_provider_capabilities() {
    let (_, deps) = setup().await;
    let metered = metered(Arc::new(fake(Vec::new())), &deps);
    assert!(metered.supports_tools());
    assert_eq!(metered.adapter(), "metered-test");
    assert_eq!(metered.capability_tags().len(), 2);
    assert!(metered.supports_tag(LlmCapabilityTag::Vision));
}

#[test]
fn metered_llm_classifies_only_health_relevant_failures() {
    assert_eq!(
        classify(&LlmError::Unauthorized),
        Some(HealthSignalKind::Unauthorized)
    );
    assert_eq!(
        classify(&LlmError::RateLimited {
            retry_after_secs: Some(4)
        }),
        Some(HealthSignalKind::RateLimited)
    );
    assert_eq!(
        classify(&LlmError::Transient),
        Some(HealthSignalKind::UpstreamError)
    );
    assert_eq!(
        classify(&LlmError::Timeout),
        Some(HealthSignalKind::Timeout)
    );
    assert_eq!(
        classify(&LlmError::Failed),
        Some(HealthSignalKind::Unreachable)
    );
    assert_eq!(classify(&LlmError::Rejected), None);
    assert_eq!(classify(&LlmError::UnsupportedCapability("video")), None);
    assert_eq!(classify(&LlmError::ToolOutcomeUnknown), None);
}

struct PendingProvider {
    inner: FakeProvider,
}

#[async_trait::async_trait]
impl LlmProvider for PendingProvider {
    fn adapter(&self) -> &'static str {
        self.inner.adapter()
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        Ok(Box::pin(
            stream::iter([Ok(LlmEvent::Activity)])
                .chain(stream::pending::<Result<LlmEvent, LlmError>>()),
        ))
    }
}
