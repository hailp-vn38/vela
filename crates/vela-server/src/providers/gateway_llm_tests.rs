use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use tokio::net::TcpListener;
use url::Url;

use super::GatewayLlmProvider;
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{GenerationOverrides, LlmCapabilityTag, LlmError, LlmProvider, LlmRequest},
    test_hub::create_test_hub_with_pool,
};
use ::llm_gateway::{
    CallMode, Gateway, GatewayModelSettings, GatewayModels, GatewayVendor, LlmGatewayHub, ModelRef,
    OAuthCallbackSubmission, StartOAuthLoginRequest,
};

pub(super) const CLAUDE: &str = "claude-sonnet-4-20250514";

const ANTHROPIC_SSE: &str = concat!(
    "event: message_start\n",
    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
    "event: message_stop\n",
    "data: {\"type\":\"message_stop\"}\n\n"
);

pub(super) fn config(model: &ModelRef, tags: &[&str]) -> GatewayModelConfig {
    GatewayModelConfig {
        binding: model.binding(),
        model: model.model().to_owned(),
        base_url: None,
        timeout_ms: 300_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(4_096),
        context_limit_tokens: Some(128_000),
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(tags.iter().map(|tag| (*tag).to_owned()).collect()),
    }
}

/// Seeds one catalog row and returns the hub that serves it.
pub(super) async fn hub_with_row(settings: GatewayModelSettings) -> Arc<LlmGatewayHub> {
    let (hub, pool) = create_test_hub_with_pool().await;
    GatewayModels::new(Some(pool))
        .create(settings)
        .await
        .expect("model row");
    hub
}

/// Seeds the catalog row of the Claude model that the facade serves, and returns the hub. The
/// facade reads the output cap and the temperature from the row, not from the provider config.
pub(super) async fn hub_serving_claude() -> Arc<LlmGatewayHub> {
    hub_with_row(GatewayModelSettings {
        max_tokens: Some(512),
        temperature_percent: Some(40),
        ..GatewayModelSettings::new(
            ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref"),
            "Claude gateway model".to_owned(),
        )
    })
    .await
}

/// Logs one Anthropic account into the hub, so a call can lease it.
pub(super) async fn anthropic_account(hub: &LlmGatewayHub, code: &str) {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude gateway model".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Anthropic login");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: code.to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete Anthropic login");
}

/// A fake Anthropic upstream that records every request body it receives.
pub(super) async fn start_upstream(bodies: Arc<Mutex<Vec<serde_json::Value>>>) -> Url {
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(bodies): State<Arc<Mutex<Vec<serde_json::Value>>>>, body: Bytes| async move {
                    bodies
                        .lock()
                        .expect("capture lock")
                        .push(serde_json::from_slice(&body).expect("upstream JSON body"));
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        ANTHROPIC_SSE,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(bodies);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Url::parse(&format!("http://{addr}/v1")).expect("upstream url")
}

/// One request the fake upstream received: its path, sorted headers and JSON body.
#[derive(Clone)]
struct Recorded {
    path: String,
    headers: Vec<(String, String)>,
    body: serde_json::Value,
}

/// A fake Anthropic upstream that records the path, headers and body of every request.
async fn start_recording_upstream(calls: Arc<Mutex<Vec<Recorded>>>) -> Url {
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(calls): State<Arc<Mutex<Vec<Recorded>>>>,
                 uri: Uri,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    let mut headers: Vec<(String, String)> = headers
                        .iter()
                        .map(|(name, value)| {
                            (
                                name.as_str().to_owned(),
                                value.to_str().unwrap_or_default().to_owned(),
                            )
                        })
                        .collect();
                    headers.sort();
                    calls.lock().expect("capture lock").push(Recorded {
                        path: uri.path().to_owned(),
                        headers,
                        body: serde_json::from_slice(&body).expect("upstream JSON body"),
                    });
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        ANTHROPIC_SSE,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(calls);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Url::parse(&format!("http://{addr}/v1")).expect("upstream url")
}

#[test]
fn gateway_model_is_served_by_the_facade_with_its_tags() {
    let model = ModelRef::parse("cx/gpt-6-luna").expect("model ref");
    let config = config(&model, &["chat"]);

    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::isolated())
        .expect("facade provider");

    assert!(provider.supports_tag(LlmCapabilityTag::Chat));
    assert!(!provider.supports_tag(LlmCapabilityTag::Audio));
}

/// G1: a `gateway:` call sends the same request through the provider as straight through the
/// facade: the same endpoint, headers and body. The model and output cap are the row's literal
/// values, not the caller's.
#[tokio::test]
async fn g1_gateway_model_call_sends_the_row_model_and_limits_upstream() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "g1_code").await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_recording_upstream(Arc::clone(&calls)).await;
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(base_url.clone()),
        max_tokens: Some(512),
        tags: Some(vec!["chat".to_owned()]),
        ..config(&model, &["chat"])
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");
    let facade = Gateway::new(hub.leases(), Duration::from_secs(30))
        .expect("facade")
        .with_endpoint(Some(base_url));
    let request = LlmRequest::text_turn("hi".to_owned());

    let mut stream = provider
        .stream(request.clone())
        .await
        .expect("provider call");
    while stream.next().await.is_some() {}
    let mut direct = facade
        .open_chat(&model, &request, CallMode::default())
        .await
        .expect("facade call")
        .events;
    while direct.next().await.is_some() {}

    let calls = calls.lock().expect("capture lock").clone();
    assert_eq!(calls.len(), 2, "each path reaches the upstream once");
    let (via_provider, via_facade) = (&calls[0], &calls[1]);
    assert_eq!(via_provider.path, "/v1/messages");
    assert_eq!(via_provider.path, via_facade.path, "the same endpoint");
    assert_eq!(via_provider.headers, via_facade.headers, "the same headers");
    assert_eq!(via_provider.body, via_facade.body, "the same body");
    assert_eq!(via_provider.body["model"], CLAUDE);
    assert_eq!(via_provider.body["max_tokens"], 512);
}

#[tokio::test]
async fn gateway_model_generation_overrides_are_clamped_once_in_upstream_body() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "code_gen").await;
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        max_tokens: Some(512),
        temperature_percent: Some(40),
        ..config(&model, &["chat"])
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    let overridden = LlmRequest {
        generation: Some(GenerationOverrides {
            max_tokens: Some(9_999),
            temperature_percent: Some(70),
            reasoning_effort: None,
        }),
        ..LlmRequest::text_turn("hi".to_owned())
    };
    for request in [overridden, LlmRequest::text_turn("hi".to_owned())] {
        let mut stream = provider.stream(request).await.expect("stream");
        while let Some(event) = stream.next().await {
            event.expect("event");
        }
    }

    let bodies = bodies.lock().expect("capture lock").clone();
    assert_eq!(bodies.len(), 2);
    // An override is clamped to the model's max_tokens, and its temperature is used.
    assert_eq!(bodies[0]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[0]["temperature"].as_f64().unwrap() - 0.7).abs() < 1e-6);
    // Without an override the body follows the row.
    assert_eq!(bodies[1]["max_tokens"].as_u64(), Some(512));
    assert!((bodies[1]["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
}

#[tokio::test]
async fn a_replacement_account_of_another_vendor_is_rejected_by_the_gateway_model() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "vendor_lock").await;
    let leases = hub.leases();
    // The account is recorded as Anthropic, which is the vendor the model is bound to.
    let mut records = leases.records_snapshot();
    let account_key = records
        .accounts
        .keys()
        .next()
        .cloned()
        .expect("the Anthropic account");
    let mut recorded = records.accounts.remove(&account_key).unwrap();

    let model = ModelRef::parse(&format!("cc/{CLAUDE}@{account_key}")).expect("ref");
    let provider = GatewayLlmProvider::new(
        &model,
        &config(&model, &["chat"]),
        &ProviderBuildContext::from_hub(&hub),
    )
    .expect("provider bound to the Anthropic account");

    // The account is swapped for one of another vendor after the provider is built.
    let mut records = leases.records_snapshot();
    records.accounts.remove(&account_key);
    records.rebuild_vendor_index();
    leases.replace_records(records);
    recorded.vendor = GatewayVendor::Gemini;
    let mut records = ::llm_gateway::GatewayRecords::default();
    records.accounts.insert(account_key, recorded);
    records.rebuild_vendor_index();
    leases.replace_records(records);

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("wrong vendor".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
}

/// A one-shot chat on a gateway model ends at the model's `max_total`, as a vision call does,
/// even while the upstream has not answered yet.
#[tokio::test]
async fn a_chat_operation_stops_at_the_model_max_total() {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "max_total").await;
    let app = Router::new().route(
        "/v1/messages",
        post(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            (
                StatusCode::OK,
                [("content-type", "text/event-stream")],
                ANTHROPIC_SSE,
            )
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("upstream url")),
        timeout_profile: Some(crate::providers::llm::timeout::TimeoutProfile::Custom),
        first_byte_ms: Some(1_000),
        idle_ms: Some(1_000),
        max_total_ms: Some(1_000),
        ..config(&model, &["chat"])
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    let started = std::time::Instant::now();
    let result = provider
        .execute_operation(crate::providers::llm::LlmOperation::Chat {
            request: LlmRequest::text_turn("slow".to_owned()),
            reasoning: false,
        })
        .await;

    assert!(matches!(result, Err(LlmError::Timeout)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(4));
}
