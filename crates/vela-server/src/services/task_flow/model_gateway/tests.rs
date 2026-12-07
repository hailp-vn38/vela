use axum::{Router, response::IntoResponse, routing::post};
use orchestrator::{
    ModelGateway, ModelMessage, ModelRequest, ModelRole, ModelUsage, RequestLimits,
};
use tokio_util::sync::CancellationToken;

use crate::{
    config::SecretString, providers::ProviderBuildContext,
    services::task_flow::agent_settings::ResolvedLlmProvider,
};

use super::ServerModelGateway;

pub(crate) fn provider(base_url: String) -> ResolvedLlmProvider {
    ResolvedLlmProvider {
        provider_ref: "config:llm:test".into(),
        name: "Test".into(),
        source: "config",
        adapter: "openai".into(),
        model: "mock-model".into(),
        base_url,
        api_key: Some(SecretString::new("test-token")),
        gateway_binding: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 1_024,
        context_limit_tokens: 16_384,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".into()],
        muse_options: None,
    }
}

pub(super) fn request() -> ModelRequest {
    ModelRequest {
        provider_id: "config:llm:test".into(),
        model_id: "mock-model".into(),
        system: "You are helpful.".into(),
        messages: vec![ModelMessage::text(ModelRole::User, "Hello")],
        tools: Vec::new(),
        params: Default::default(),
        limits: RequestLimits::default(),
    }
}

pub(super) async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}/v1")
}

pub(super) fn sse_router(sse: &'static str) -> Router {
    Router::new().route(
        "/v1/responses",
        post(move || async move { ([("content-type", "text/event-stream")], sse).into_response() }),
    )
}

pub(super) fn build(provider: ResolvedLlmProvider) -> ServerModelGateway {
    ServerModelGateway::new(&[provider], &ProviderBuildContext::isolated(), None, None)
}

#[tokio::test]
async fn direct_text_stream_completes() {
    let url = serve(sse_router(concat!(
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"<thi\"}\n\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"nk>hidden</think>Hello \"}\n\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"there\"}\n\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":8,\"output_tokens\":3}}}\n\n",
    )))
    .await;
    let gateway = build(provider(url));
    let preview = std::sync::Mutex::new(String::new());
    let response = gateway
        .complete(&request(), &CancellationToken::new(), &|event| {
            if let orchestrator::StreamEvent::TextDelta(text) = event {
                preview.lock().unwrap().push_str(&text);
            }
        })
        .await
        .unwrap();
    assert_eq!(response.text, "Hello there");
    assert_eq!(response.usage, Some(ModelUsage::new(8, 3)));
    assert_eq!(preview.into_inner().unwrap(), "Hello there");
}

const TOOL_STREAM: &str = concat!(
    "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"function_call\",\"id\":\"item-1\",\"call_id\":\"call-1\",\"name\":\"echo\"}}\n\n",
    "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"item-1\",\"delta\":\"{\\\"text\\\":\"}\n\n",
    "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"item-1\",\"delta\":\"\\\"hi\\\"}\"}\n\n",
    "data: {\"type\":\"response.completed\"}\n\n",
);

const TEXT_STREAM: &str = concat!(
    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"done\"}\n\n",
    "data: {\"type\":\"response.completed\"}\n\n",
);

#[tokio::test]
async fn direct_tool_call_deltas_are_assembled() {
    let gateway = build(provider(serve(sse_router(TOOL_STREAM)).await));
    let response = gateway
        .complete(&request(), &CancellationToken::new(), &|_| {})
        .await
        .unwrap();
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].id, "call-1");
    assert_eq!(response.tool_calls[0].name, "echo");
    assert_eq!(
        response.tool_calls[0].arguments,
        serde_json::json!({"text": "hi"})
    );
}

#[tokio::test]
async fn direct_stream_error_midway_is_err_not_partial() {
    for sse in [
        concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
            "data: {\"type\":\"response.failed\",\"message\":\"secret echoed by upstream\"}\n\n",
        ),
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
    ] {
        let gateway = build(provider(serve(sse_router(sse)).await));
        let request = request();
        let result = gateway
            .complete(&request, &CancellationToken::new(), &|_| {})
            .await;
        assert_eq!(result, Err(orchestrator::GatewayError::Protocol));
        assert!(
            !gateway
                .take_last_error_detail(&request.provider_id)
                .unwrap()
                .contains("secret")
        );
        assert!(
            gateway
                .take_last_error_detail(&request.provider_id)
                .is_none()
        );
    }
}

#[tokio::test]
async fn malformed_tool_arguments_return_a_protocol_error() {
    let gateway = build(provider(serve(sse_router(concat!(
        "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"function_call\",\"id\":\"item-1\",\"call_id\":\"call-1\",\"name\":\"echo\",\"arguments\":\"{broken\"}}\n\n",
        "data: {\"type\":\"response.completed\"}\n\n",
    ))).await));
    let request = request();
    let error = gateway
        .complete(&request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code(), "PROVIDER_PROTOCOL_ERROR");
    assert!(
        gateway
            .take_last_error_detail(&request.provider_id)
            .unwrap()
            .contains("malformed tool arguments")
    );
}

#[tokio::test]
async fn cancel_aborts_request() {
    let cancel = CancellationToken::new();
    let app = Router::new().route(
        "/v1/responses",
        post(|| async {
            use futures_util::StreamExt;
            let first = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
                    b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
                ))
            });
            let body = axum::body::Body::from_stream(first.chain(futures_util::stream::pending()));
            ([("content-type", "text/event-stream")], body)
        }),
    );
    let gateway = build(provider(serve(app).await));
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        gateway.complete(&request(), &cancel, &|event| {
            if matches!(event, orchestrator::StreamEvent::TextDelta(_)) {
                cancel.cancel();
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(result, Err(orchestrator::GatewayError::Cancelled));
}

#[tokio::test]
async fn usage_falls_back_to_estimate() {
    let gateway = build(provider(serve(sse_router(TEXT_STREAM)).await));
    let response = gateway
        .complete(&request(), &CancellationToken::new(), &|_| {})
        .await
        .unwrap();
    assert_eq!(response.usage, Some(ModelUsage::new(6, 1)));
}

#[tokio::test]
async fn error_codes_keep_provider_prefix() {
    use axum::http::StatusCode;
    let app = Router::new().route(
        "/v1/responses",
        post(|| async { (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "7")]) }),
    );
    let gateway = build(provider(serve(app).await));
    let request = request();
    let error = gateway
        .complete(&request, &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();
    assert_eq!(
        error,
        orchestrator::GatewayError::RateLimited {
            retry_after_secs: Some(7)
        }
    );
    assert_eq!(error.code(), "PROVIDER_RATE_LIMITED");
    let missing = orchestrator::ModelRequest {
        provider_id: "missing".into(),
        ..request
    };
    let error = gateway
        .complete(&missing, &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code(), "MODEL_NOT_CONFIGURED");
}

#[test]
fn providers_fingerprint_changes_with_endpoint() {
    let mut entry = provider("https://a.example/v1".into());
    let gateway = build(entry.clone());
    let first = gateway.providers();
    entry.api_key = Some(SecretString::new("rotated"));
    gateway.reload(&[entry.clone()]);
    assert_eq!(first, gateway.providers());
    entry.base_url = "https://b.example/v1".into();
    gateway.reload(&[entry.clone()]);
    let second = gateway.providers();
    assert_ne!(first[0].fingerprint, second[0].fingerprint);
    entry.model = "other-model".into();
    gateway.reload(&[entry.clone()]);
    let third = gateway.providers();
    assert_ne!(second[0].fingerprint, third[0].fingerprint);
    entry.gateway_binding = Some(crate::services::llm_gateway::GatewayBinding::Pool(
        crate::services::llm_gateway::GatewayVendor::GithubCopilot,
    ));
    gateway.reload(&[entry]);
    assert_ne!(third[0].fingerprint, gateway.providers()[0].fingerprint);
}

mod runtime;
