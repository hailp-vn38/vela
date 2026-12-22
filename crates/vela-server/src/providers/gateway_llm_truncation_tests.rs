//! A `gateway:` stream whose upstream closes before its end marker ends with `Transient`, and a
//! one-shot chat fails the same way. The cut answer is never read as complete.

use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use tokio::net::TcpListener;
use url::Url;

use super::{GatewayLlmProvider, tests::anthropic_account, tests::hub_serving_claude};
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{LlmError, LlmEvent, LlmOperation, LlmProvider, LlmRequest},
};
use ::llm_gateway::ModelRef;

/// Text, then the connection closes before `message_stop`.
const CUT_SSE: &str = concat!(
    "event: content_block_delta\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\n",
);

async fn cut_upstream() -> Url {
    let app = Router::new().route(
        "/v1/messages",
        post(|| async {
            (
                StatusCode::OK,
                [("content-type", "text/event-stream")],
                CUT_SSE,
            )
                .into_response()
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Url::parse(&format!("http://{addr}/v1")).expect("upstream url")
}

async fn cut_provider() -> GatewayLlmProvider {
    let hub = hub_serving_claude().await;
    anthropic_account(&hub, "cut_upstream").await;
    let model = ModelRef::parse(&format!("cc/{}", super::tests::CLAUDE)).expect("model ref");
    let config = GatewayModelConfig {
        base_url: Some(cut_upstream().await),
        ..super::tests::config(&model, &["chat"])
    };
    GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider")
}

#[tokio::test]
async fn a_cut_upstream_stream_ends_with_a_transient_error_and_no_finished() {
    let provider = cut_provider().await;

    let events: Vec<_> = provider
        .stream(LlmRequest::text_turn("hello".to_owned()))
        .await
        .expect("stream opens")
        .collect()
        .await;

    assert!(
        events
            .iter()
            .any(|event| matches!(event, Ok(LlmEvent::TextDelta(text)) if text == "ok")),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(Err(LlmError::Transient))),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Ok(LlmEvent::Finished))),
        "{events:?}"
    );
}

#[tokio::test]
async fn a_cut_one_shot_chat_fails_instead_of_returning_the_partial_text() {
    let provider = cut_provider().await;

    let result = provider
        .execute_operation(LlmOperation::Chat {
            request: LlmRequest::text_turn("hello".to_owned()),
            reasoning: false,
        })
        .await;

    assert!(matches!(result, Err(LlmError::Transient)), "{result:?}");
}
