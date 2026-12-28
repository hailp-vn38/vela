//! Headers of a Codex call, and what is resent on the same account or moved to another one.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use llm_types::{LlmError, LlmEvent, LlmRequest};
use serde_json::Value;
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

const HANDSHAKE: &str = concat!(
    "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"error\":null}}\n\n",
    ": keep-alive\n\n",
    "data: {\"type\":\"response.in_progress\"}\n\n",
);
const OUTPUT: &str = concat!(
    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
    "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\n",
);
const OVERLOADED: &str = "data: {\"type\":\"error\",\"error\":{\"code\":\"server_is_overloaded\",\"message\":\"busy\"}}\n\n";
const AT_CAPACITY: &str = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"Selected model is at capacity. Please try a different model.\"}}}\n\n";
const UNSUPPORTED: &str = r#"{"detail":"The 'gpt-6-sol' model is not supported when using Codex with a ChatGPT account."}"#;

type Reply = (u16, &'static str);
type Seen = Vec<(HeaderMap, Value)>;

struct Upstream {
    replies: Vec<Reply>,
    seen: Mutex<Seen>,
}

/// Answers with `replies` in order, each 200 after a handshake, then with a complete stream.
async fn call(accounts: usize, replies: Vec<Reply>) -> (Result<String, LlmError>, Seen) {
    let upstream = Arc::new(Upstream {
        replies,
        seen: Mutex::default(),
    });
    let app = Router::new()
        .route(
            "/backend-api/codex/responses",
            post(
                |State(upstream): State<Arc<Upstream>>,
                 headers: HeaderMap,
                 axum::Json(body): axum::Json<Value>| async move {
                    let mut seen = upstream.seen.lock().expect("seen");
                    let (status, text) = upstream
                        .replies
                        .get(seen.len())
                        .copied()
                        .unwrap_or((200, OUTPUT));
                    seen.push((headers, body));
                    if status == 200 {
                        return format!("{HANDSHAKE}{text}").into_response();
                    }
                    (StatusCode::from_u16(status).expect("status"), text).into_response()
                },
            ),
        )
        .with_state(Arc::clone(&upstream));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let hub = create_test_hub().await;
    for index in 0..accounts {
        let challenge = hub
            .start_oauth_login(StartOAuthLoginRequest {
                vendor: GatewayVendor::OpenaiCodex,
                label: format!("codex {index}"),
                redirect_uri: None,
            })
            .await
            .expect("start codex oauth");
        hub.complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: format!("codex_retry_{index}"),
                state: None,
            },
        )
        .await
        .expect("complete codex oauth");
    }
    let provider = WireHarness::new(
        &hub,
        &WireConfig {
            gateway_binding: GatewayBinding::Pool(GatewayVendor::OpenaiCodex),
            model: "gpt-6-sol".to_owned(),
            base_url: Some(Url::parse(&format!("http://{addr}/backend-api/codex")).expect("url")),
            max_tokens: None,
            reasoning_effort: None,
            temperature_percent: None,
        },
    );
    let result = match provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
    {
        Ok(mut stream) => {
            let mut text = String::new();
            while let Some(event) = stream.next().await {
                if let Ok(LlmEvent::TextDelta(delta)) = event {
                    text.push_str(&delta);
                }
            }
            Ok(text)
        }
        Err(error) => Err(error),
    };
    let seen = upstream.seen.lock().expect("seen").clone();
    (result, seen)
}

fn accounts_used(seen: &Seen) -> Vec<&str> {
    seen.iter()
        .map(|(headers, _)| headers["authorization"].to_str().expect("token"))
        .collect()
}

#[tokio::test]
async fn a_lite_call_carries_the_session_and_lite_headers() {
    let (result, seen) = call(1, vec![]).await;
    assert_eq!(result, Ok("ok".to_owned()));
    let (headers, body) = &seen[0];
    assert_eq!(headers["accept"], "text/event-stream");
    assert_eq!(headers["content-type"], "application/json");
    assert_eq!(headers["originator"], "codex_cli_rs");
    assert_eq!(headers["x-openai-internal-codex-responses-lite"], "true");
    assert_eq!(
        headers["session_id"],
        body["prompt_cache_key"].as_str().expect("cache key")
    );
}

#[tokio::test]
async fn transient_statuses_are_resent_on_the_same_account() {
    let (result, seen) = call(1, vec![(502, ""), (503, ""), (504, "")]).await;
    assert!(result.is_err(), "a third failure is past the 504 budget");
    assert_eq!(seen.len(), 3);

    let (result, seen) = call(1, vec![(503, ""); 9]).await;
    assert_eq!(result, Err(LlmError::Transient));
    assert_eq!(seen.len(), 4);

    let (result, seen) = call(1, vec![(500, "")]).await;
    assert_eq!(result, Err(LlmError::Transient));
    assert_eq!(seen.len(), 1);
}

#[tokio::test]
async fn an_overload_inside_the_stream_moves_to_another_account() {
    for reply in [OVERLOADED, AT_CAPACITY] {
        let (result, seen) = call(2, vec![(200, reply)]).await;
        assert_eq!(result, Ok("ok".to_owned()));
        let accounts = accounts_used(&seen);
        assert_eq!(accounts.len(), 2);
        assert_ne!(accounts[0], accounts[1]);
    }
}

#[tokio::test]
async fn the_last_account_is_asked_again_unless_the_model_is_full() {
    let (result, seen) = call(1, vec![(200, OVERLOADED); 2]).await;
    assert_eq!(result, Ok("ok".to_owned()));
    assert_eq!(seen.len(), 3);

    let (result, seen) = call(1, vec![(200, OVERLOADED); 9]).await;
    assert_eq!(result, Err(LlmError::Transient));
    assert_eq!(seen.len(), 4);

    let (result, seen) = call(1, vec![(200, AT_CAPACITY)]).await;
    assert_eq!(result, Err(LlmError::Transient));
    assert_eq!(seen.len(), 1);
}

#[tokio::test]
async fn an_unsupported_model_falls_back_in_the_shape_of_the_fallback_model() {
    let (result, seen) = call(1, vec![(400, UNSUPPORTED)]).await;
    assert_eq!(result, Ok("ok".to_owned()));
    let (headers, body) = &seen[1];
    assert_eq!(body["model"], "gpt-5.6-terra");
    assert_eq!(body["input"][0]["role"], "user");
    assert!(!headers.contains_key("x-openai-internal-codex-responses-lite"));
}
