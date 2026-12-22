//! Strict completion: a stream cut before the upstream's end marker emits no `Finished`, so a
//! caller can tell a cut answer from a complete one. Each vendor cuts in its own way.

use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use llm_types::{LlmError, LlmEvent, LlmRequest};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

/// Serves one fixed SSE body on `path` and returns the address it listens on.
async fn serve(path: &'static str, sse: &'static str) -> std::net::SocketAddr {
    let app = Router::new().route(
        path,
        post(move || async move {
            (StatusCode::OK, [("content-type", "text/event-stream")], sse).into_response()
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn login(hub: &crate::LlmGatewayHub, vendor: GatewayVendor, code: &str) {
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor,
            label: code.to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start login");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: code.to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete login");
}

/// Opens a strict call against the fixture and collects every event it yields.
async fn strict_events(
    hub: &crate::LlmGatewayHub,
    vendor: GatewayVendor,
    model: &str,
    base_url: Url,
) -> Vec<Result<LlmEvent, LlmError>> {
    let config = WireConfig {
        gateway_binding: GatewayBinding::Pool(vendor),
        model: model.to_owned(),
        base_url: Some(base_url),
        max_tokens: Some(512),
        temperature_percent: None,
        reasoning_effort: None,
    };
    let harness = WireHarness::new(hub, &config);
    let call = harness
        .open_chat_stream_call(&LlmRequest::text_turn("hello".to_owned()))
        .await
        .expect("open strict stream");
    call.events.collect().await
}

fn has_finished(events: &[Result<LlmEvent, LlmError>]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Ok(LlmEvent::Finished)))
}

fn has_text(events: &[Result<LlmEvent, LlmError>], text: &str) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Ok(LlmEvent::TextDelta(delta)) if delta == text))
}

const ANTHROPIC_START: &str = concat!(
    "event: message_start\n",
    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
);

#[tokio::test]
async fn strict_anthropic_stream_without_message_stop_has_no_finished() {
    let hub = create_test_hub().await;
    login(&hub, GatewayVendor::Anthropic, "strict_anthropic_cut").await;
    let addr = serve("/v1/messages", ANTHROPIC_START).await;

    let events = strict_events(
        &hub,
        GatewayVendor::Anthropic,
        "claude-sonnet-4-20250514",
        Url::parse(&format!("http://{addr}/v1")).expect("url"),
    )
    .await;

    assert!(has_text(&events, "ok"), "fixture is read: {events:?}");
    assert!(!has_finished(&events), "{events:?}");
}

#[tokio::test]
async fn strict_anthropic_stream_with_message_stop_finishes() {
    let hub = create_test_hub().await;
    login(&hub, GatewayVendor::Anthropic, "strict_anthropic_full").await;
    let sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );
    let addr = serve("/v1/messages", sse).await;

    let events = strict_events(
        &hub,
        GatewayVendor::Anthropic,
        "claude-sonnet-4-20250514",
        Url::parse(&format!("http://{addr}/v1")).expect("url"),
    )
    .await;

    assert!(has_finished(&events), "{events:?}");
}

#[tokio::test]
async fn strict_gemini_error_payload_mid_stream_is_an_error_without_finished() {
    let hub = create_test_hub().await;
    login(&hub, GatewayVendor::Gemini, "strict_gemini_error").await;
    let addr = serve(
        "/v1internal:streamGenerateContent",
        concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]}}]}\n\n",
            "data: {\"error\":{\"code\":500,\"message\":\"upstream dropped\"}}\n\n",
        ),
    )
    .await;

    let events = strict_events(
        &hub,
        GatewayVendor::Gemini,
        "gemini-3.8-flash",
        Url::parse(&format!("http://{addr}/v1internal")).expect("url"),
    )
    .await;

    assert!(has_text(&events, "ok"), "fixture is read: {events:?}");
    assert!(
        matches!(events.last(), Some(Err(LlmError::Failed))),
        "{events:?}"
    );
    assert!(!has_finished(&events), "{events:?}");
}

#[tokio::test]
async fn strict_gemini_stream_without_finish_reason_has_no_finished() {
    let hub = create_test_hub().await;
    login(&hub, GatewayVendor::Gemini, "strict_gemini_cut").await;
    let addr = serve(
        "/v1internal:streamGenerateContent",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]}}]}\n\n",
    )
    .await;

    let events = strict_events(
        &hub,
        GatewayVendor::Gemini,
        "gemini-3.8-flash",
        Url::parse(&format!("http://{addr}/v1internal")).expect("url"),
    )
    .await;

    assert!(has_text(&events, "ok"), "fixture is read: {events:?}");
    assert!(!has_finished(&events), "{events:?}");
}

#[tokio::test]
async fn strict_codex_response_incomplete_is_an_error_without_finished() {
    let hub = create_test_hub().await;
    login(&hub, GatewayVendor::OpenaiCodex, "strict_codex_incomplete").await;
    let addr = serve(
        "/backend-api/codex/responses",
        concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
            "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n",
        ),
    )
    .await;

    let events = strict_events(
        &hub,
        GatewayVendor::OpenaiCodex,
        "gpt-5.3-codex",
        Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url"),
    )
    .await;

    assert!(has_text(&events, "ok"), "fixture is read: {events:?}");
    assert!(
        matches!(events.last(), Some(Err(LlmError::Failed))),
        "{events:?}"
    );
    assert!(!has_finished(&events), "{events:?}");
}
