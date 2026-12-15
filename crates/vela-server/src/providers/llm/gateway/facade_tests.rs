use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::net::TcpListener;
use url::Url;

use crate::{
    providers::llm::{LlmProvider, LlmRequest},
    services::llm_gateway::{
        CallOptions, Gateway, GatewayBinding, GatewayVendor, OAuthCallbackSubmission,
        StartOAuthLoginRequest,
    },
};

use super::{GatewayHttpProvider, LlmGatewayConfig, tests::create_test_hub};

/// One request as the fake upstream received it: every header, sorted, and the JSON body.
#[derive(Debug, PartialEq)]
struct UpstreamRequest {
    headers: Vec<(String, String)>,
    body: Value,
}

type Captured = Arc<Mutex<Vec<UpstreamRequest>>>;

const ANTHROPIC_SSE: &str = concat!(
    "event: message_start\n",
    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
    "event: message_stop\n",
    "data: {\"type\":\"message_stop\"}\n\n"
);

async fn start_upstream(captured: Captured) -> Url {
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(captured): State<Captured>, headers: HeaderMap, body: Bytes| async move {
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
                    let body = serde_json::from_slice(&body).expect("upstream JSON body");
                    captured
                        .lock()
                        .expect("capture lock")
                        .push(UpstreamRequest { headers, body });
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        ANTHROPIC_SSE,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(captured);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Url::parse(&format!("http://{addr}/v1")).expect("upstream url")
}

/// G1: the same model, binding and account must produce the same upstream request whether the
/// call goes through `GatewayHttpProvider` or straight through the `Gateway::open_chat` facade.
#[tokio::test]
async fn g1_facade_request_matches_provider_request() {
    const MODEL: &str = "claude-sonnet-4-20250514";
    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "G1 Claude".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Anthropic login");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "g1_code".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete Anthropic login");

    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&captured)).await;
    let binding = GatewayBinding::Pool(GatewayVendor::Anthropic);
    let request = LlmRequest::text_turn("hi".to_owned());

    let config = LlmGatewayConfig {
        gateway_binding: binding.clone(),
        model: MODEL.to_owned(),
        base_url: Some(base_url.clone()),
        timeout_ms: 5_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: Some(512),
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: Some(vec!["chat".to_owned()]),
        account_concurrency: None,
        cdp_port: None,
        headless: None,
    };
    let provider = GatewayHttpProvider::with_hub(&config, Arc::clone(&hub)).expect("provider");
    let mut provider_stream = provider
        .stream(request.clone())
        .await
        .expect("provider call");
    while provider_stream.next().await.is_some() {}

    let gateway = Gateway::new(hub.leases(), Duration::from_secs(150)).expect("gateway");
    let options = CallOptions {
        bound_vendor: GatewayVendor::Anthropic,
        model: MODEL.to_owned(),
        base_url: Some(base_url),
        max_tokens: Some(512),
        temperature_percent: None,
        reasoning_effort: None,
        strict_completion: false,
    };
    let mut facade_stream = gateway
        .open_chat_on_binding(&binding, &request, &options)
        .await
        .expect("facade call")
        .events;
    while facade_stream.next().await.is_some() {}

    let upstream = captured.lock().expect("capture lock");
    assert_eq!(upstream.len(), 2, "both calls reach the upstream");
    assert_eq!(
        upstream[0], upstream[1],
        "facade and provider send the same request"
    );
    assert_eq!(upstream[1].body["model"], MODEL);
    assert_eq!(upstream[1].body["max_tokens"], 512);
}
