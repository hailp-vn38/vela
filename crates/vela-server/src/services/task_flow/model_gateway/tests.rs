use axum::{Router, response::IntoResponse, routing::post};
use orchestrator::{
    ModelGateway, ModelMessage, ModelRequest, ModelRole, ModelUsage, RequestLimits,
};
use tokio_util::sync::CancellationToken;

use crate::{
    config::SecretString,
    providers::{
        ProviderBuildContext,
        llm::{ChatMessage, LlmEvent, ToolCall},
    },
    services::task_flow::agent_settings::ResolvedLlmProvider,
};

use super::ServerModelGateway;

pub(crate) fn provider(base_url: String) -> ResolvedLlmProvider {
    ResolvedLlmProvider {
        provider_ref: "test".into(),
        name: "Test".into(),
        source: "config",
        adapter: "openai".into(),
        model: "mock-model".into(),
        base_url,
        api_key: Some(SecretString::new("test-token")),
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
        gateway_model: None,
    }
}

pub(super) fn request() -> ModelRequest {
    ModelRequest {
        provider_id: "test".into(),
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
async fn tool_call_signature_is_sent_back_to_the_model() {
    let call = ToolCall {
        id: "c1".into(),
        name: "list".into(),
        arguments: serde_json::json!({}),
        signature: Some("c2ln".into()),
    };
    let events =
        futures_util::stream::iter([Ok(LlmEvent::ToolCall(call.clone())), Ok(LlmEvent::Finished)]);
    let mut request = request();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let Ok((response, _)) = super::collect::collect(
        ::llm_gateway::GatewayCallStream::direct(Box::pin(events)),
        &request,
        deadline,
        &|_| {},
    )
    .await
    else {
        panic!("the stream finishes");
    };
    request
        .messages
        .push(ModelMessage::assistant_with_calls("", response.tool_calls));

    assert_eq!(
        super::convert::llm_request(&request).messages.last(),
        Some(&ChatMessage::AssistantToolCalls { calls: vec![call] })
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

/// Signals when the server drops the response body, which hyper does once the client disconnects.
struct DropSignal(Option<tokio::sync::oneshot::Sender<()>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

#[tokio::test]
async fn cancel_aborts_request() {
    use futures_util::StreamExt;

    let cancel = CancellationToken::new();
    let (dropped_tx, dropped_rx) = tokio::sync::oneshot::channel();
    let dropped_tx = std::sync::Arc::new(std::sync::Mutex::new(Some(dropped_tx)));
    let app = Router::new().route(
        "/v1/responses",
        post(move || async move {
            let signal = DropSignal(dropped_tx.lock().unwrap().take());
            let first = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
                    b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
                ))
            });
            let rest = futures_util::stream::pending().map(move |item| {
                let _keep = &signal;
                item
            });
            let body = axum::body::Body::from_stream(first.chain(rest));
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
    // The HTTP request itself is closed, not just abandoned by the caller.
    tokio::time::timeout(std::time::Duration::from_secs(3), dropped_rx)
        .await
        .expect("server still streaming after cancel")
        .unwrap();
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
    for (status, code) in [
        (StatusCode::TOO_MANY_REQUESTS, "PROVIDER_RATE_LIMITED"),
        (StatusCode::UNAUTHORIZED, "PROVIDER_AUTH_FAILED"),
        (StatusCode::FORBIDDEN, "PROVIDER_AUTH_FAILED"),
        (StatusCode::BAD_REQUEST, "PROVIDER_INVALID_REQUEST"),
        (StatusCode::GATEWAY_TIMEOUT, "PROVIDER_TIMEOUT"),
        (StatusCode::SERVICE_UNAVAILABLE, "PROVIDER_UNAVAILABLE"),
    ] {
        let app = Router::new().route(
            "/v1/responses",
            post(move || async move { (status, [("retry-after", "7")]) }),
        );
        let gateway = build(provider(serve(app).await));
        let error = gateway
            .complete(&request(), &CancellationToken::new(), &|_| {})
            .await
            .unwrap_err();
        assert_eq!(error.code(), code, "HTTP {status}");
        if status == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(
                error,
                orchestrator::GatewayError::RateLimited {
                    retry_after_secs: Some(7)
                }
            );
        }
    }

    // Nothing listens on this port: a refused connection is an unavailable provider.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", closed.local_addr().unwrap());
    drop(closed);
    let error = build(provider(url))
        .complete(&request(), &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code(), "PROVIDER_UNAVAILABLE");

    let gateway = build(provider("https://unused.example/v1".into()));
    let missing = orchestrator::ModelRequest {
        provider_id: "missing".into(),
        ..request()
    };
    let error = gateway
        .complete(&missing, &CancellationToken::new(), &|_| {})
        .await
        .unwrap_err();
    assert_eq!(error.code(), "MODEL_NOT_CONFIGURED");
}

#[test]
fn gateway_route_errors_keep_provider_prefix() {
    use llm_gateway::{FailureKind, GatewayCallError, GatewayCallErrorKind, NoLease};
    for (kind, code) in [
        // The pool cools an account down only after a rate-limited call.
        (
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
                retry_after_secs: None,
            }),
            "PROVIDER_RATE_LIMITED",
        ),
        (
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth),
            "PROVIDER_AUTH_FAILED",
        ),
        (
            GatewayCallErrorKind::NoLease(NoLease::Unavailable),
            "PROVIDER_UNAVAILABLE",
        ),
        (
            GatewayCallErrorKind::Attempt(FailureKind::Unauthorized),
            "PROVIDER_AUTH_FAILED",
        ),
        (
            GatewayCallErrorKind::Attempt(FailureKind::Transient),
            "PROVIDER_UNAVAILABLE",
        ),
        // An unreadable answer is a protocol failure, as it is on a direct route.
        (
            GatewayCallErrorKind::Attempt(FailureKind::Fatal),
            "PROVIDER_PROTOCOL_ERROR",
        ),
        (
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited {
                retry_after_secs: Some(3),
            }),
            "PROVIDER_RATE_LIMITED",
        ),
        (
            GatewayCallErrorKind::Attempt(FailureKind::Rejected),
            "PROVIDER_INVALID_REQUEST",
        ),
    ] {
        let failure = super::gateway::call_error(GatewayCallError {
            kind,
            account_key: None,
            detail: Some("upstream body".into()),
        });
        assert_eq!(failure.error.code(), code, "{kind:?}");
        assert!(!failure.detail.unwrap().contains("upstream body"));
    }
}

/// The agent route and the `gateway:` provider read one classification of a gateway failure, so
/// a failure sends the same health signal whichever path made the call.
#[test]
fn gateway_failures_send_the_same_health_signal_on_both_paths() {
    use crate::providers::llm::{LlmError, metered::classify};
    use llm_gateway::{FailureKind, GatewayCallError, GatewayCallErrorKind, NoLease};
    for kind in [
        GatewayCallErrorKind::NoLease(NoLease::CoolingDown {
            retry_after_secs: None,
        }),
        GatewayCallErrorKind::NoLease(NoLease::NeedsReauth),
        GatewayCallErrorKind::NoLease(NoLease::Unavailable),
        GatewayCallErrorKind::Attempt(FailureKind::Unauthorized),
        GatewayCallErrorKind::Attempt(FailureKind::Transient),
        GatewayCallErrorKind::Attempt(FailureKind::Fatal),
        GatewayCallErrorKind::Attempt(FailureKind::RateLimited {
            retry_after_secs: None,
        }),
        GatewayCallErrorKind::Attempt(FailureKind::Rejected),
    ] {
        let error = GatewayCallError {
            kind,
            account_key: None,
            detail: None,
        };
        let provider = classify(&LlmError::from(error.clone()));
        assert_eq!(
            super::gateway::call_error(error).health,
            provider,
            "{kind:?}"
        );
    }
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
}

mod gateway_models;
mod runtime;
