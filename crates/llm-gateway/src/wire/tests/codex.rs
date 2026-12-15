use std::sync::Arc;

use axum::{Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use llm_types::{LlmEvent, LlmRequest};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

#[tokio::test]
async fn llm_gateway_codex_reasoning_activity() {
    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Codex Activity".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start codex");
    hub.complete_oauth_login(
        &ch.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "codex_act_1".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete codex");

    let app = Router::new().route(
        "/backend-api/codex/responses",
        post(|| async move {
            let sse = concat!(
                "data: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"thinking step 1\"}\n\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Ket qua\"}\n\n",
                "data: [DONE]\n\n"
            );
            (
                StatusCode::OK,
                [("content-type", "text/event-stream")],
                sse,
            )
                .into_response()
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
        model: "gpt-5.3-codex".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url")),
        max_tokens: Some(512),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &cfg);
    let mut stream = provider
        .stream(LlmRequest::text_turn("hello".to_owned()))
        .await
        .expect("open stream");

    let mut events = Vec::new();
    while let Some(ev) = stream.next().await {
        let ev = ev.expect("event");
        let is_done = matches!(ev, LlmEvent::Finished);
        events.push(ev);
        if is_done {
            break;
        }
    }
    assert!(
        events.contains(&LlmEvent::Activity),
        "reasoning SSE event must emit LlmEvent::Activity"
    );
    assert!(events.contains(&LlmEvent::TextDelta("Ket qua".to_owned())));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, LlmEvent::Usage(_))),
        "Codex streams without response usage must leave usage unknown"
    );
}

#[tokio::test]
async fn concurrent_gateway_calls_keep_their_own_error_details() {
    use tokio::sync::Barrier;

    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Parallel detail account".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Codex login");
    let account = hub
        .complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "parallel_detail_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete Codex login");

    let barrier = Arc::new(Barrier::new(2));
    let route_barrier = Arc::clone(&barrier);
    let app = Router::new()
        .route(
            "/backend-api/codex/responses",
            post(
                move |State(barrier): State<Arc<Barrier>>, body: axum::body::Bytes| async move {
                    let request: serde_json::Value =
                        serde_json::from_slice(&body).expect("request JSON");
                    let detail = request["input"][0]["content"][0]["text"]
                        .as_str()
                        .expect("user input")
                        .to_owned();
                    barrier.wait().await;
                    let body = serde_json::json!({
                        "error": {"code": "request_rejected", "message": format!("detail {detail}")}
                    });
                    (StatusCode::BAD_REQUEST, body.to_string())
                },
            ),
        )
        .with_state(route_barrier);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = WireConfig {
        gateway_binding: GatewayBinding::Account(account.account_key.clone()),
        model: "gpt-5.6-terra".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url")),
        max_tokens: Some(256),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &config);

    let first_request = LlmRequest::text_turn("A".to_owned());
    let second_request = LlmRequest::text_turn("B".to_owned());
    let (first, second) = tokio::join!(
        provider.open_chat_stream_call(&first_request, false),
        provider.open_chat_stream_call(&second_request, false),
    );
    let first_detail = first
        .expect_err("first call is rejected")
        .detail
        .expect("first call detail");
    let second_detail = second
        .expect_err("second call is rejected")
        .detail
        .expect("second call detail");

    assert!(first_detail.contains("detail A"), "{first_detail}");
    assert!(second_detail.contains("detail B"), "{second_detail}");
}
