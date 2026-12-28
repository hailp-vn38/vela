//! What the Antigravity wire resends on the same account, and what it does not.

use std::sync::{Arc, Mutex};

use axum::{Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use llm_types::{ChatMessage, LlmError, LlmRequest};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

const SSE: &str = "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"ok\"}]},\"finishReason\":\"STOP\"}]}}\n\n";
const REFUSED: &str = r#"{"error":{"code":429,"message":"Resource has been exhausted (e.g. check quota).","status":"RESOURCE_EXHAUSTED"}}"#;

struct Upstream {
    replies: Vec<(u16, Option<&'static str>, &'static str)>,
    bodies: Mutex<Vec<Value>>,
}

/// Answers with `replies` in order, then with a complete stream. Returns the call's result and the
/// bodies the upstream received.
async fn call(
    replies: Vec<(u16, Option<&'static str>, &'static str)>,
) -> (Result<(), LlmError>, Vec<Value>) {
    let upstream = Arc::new(Upstream {
        replies,
        bodies: Mutex::default(),
    });
    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(
                |State(upstream): State<Arc<Upstream>>, axum::Json(body): axum::Json<Value>| async move {
                    let mut bodies = upstream.bodies.lock().expect("bodies");
                    let reply = upstream.replies.get(bodies.len()).copied();
                    bodies.push(body);
                    let Some((status, retry_after, text)) = reply else {
                        return SSE.into_response();
                    };
                    let mut response =
                        (StatusCode::from_u16(status).expect("status"), text).into_response();
                    if let Some(secs) = retry_after {
                        response
                            .headers_mut()
                            .insert("retry-after", secs.parse().expect("header"));
                    }
                    response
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
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "retry".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start gemini oauth");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "retry_code".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete gemini oauth");
    let provider = WireHarness::new(
        &hub,
        &WireConfig {
            gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
            model: "gemini-3.8-flash".to_owned(),
            base_url: Some(Url::parse(&format!("http://{addr}/v1internal")).expect("url")),
            max_tokens: None,
            reasoning_effort: None,
            temperature_percent: None,
        },
    );
    let mut request = LlmRequest::text_turn("hi".to_owned());
    request.messages.insert(
        0,
        ChatMessage::System {
            content: "house rules".to_owned(),
        },
    );
    let result = match provider.stream(request).await {
        Ok(mut stream) => {
            while stream.next().await.is_some() {}
            Ok(())
        }
        Err(error) => Err(error),
    };
    let bodies = upstream.bodies.lock().expect("bodies").clone();
    (result, bodies)
}

#[tokio::test]
async fn transient_statuses_are_resent_up_to_three_times() {
    let (result, bodies) = call(vec![(500, None, ""), (502, None, ""), (503, Some("1"), "")]).await;
    assert_eq!(result, Ok(()));
    assert_eq!(bodies.len(), 4);

    let (result, bodies) = call(vec![(503, None, ""); 9]).await;
    assert!(result.is_err());
    assert_eq!(bodies.len(), 4);
}

#[tokio::test]
async fn other_failures_are_not_resent() {
    for reply in [
        (503, Some("60"), ""),
        (504, None, ""),
        (400, None, ""),
        (
            429,
            None,
            r#"{"error":{"message":"Individual quota reached"}}"#,
        ),
    ] {
        let (result, bodies) = call(vec![reply]).await;
        assert!(result.is_err(), "{reply:?}");
        assert_eq!(bodies.len(), 1, "{reply:?}");
    }
}

#[tokio::test]
async fn a_refused_prompt_is_resent_once_in_the_first_user_turn() {
    let (result, bodies) = call(vec![(429, None, REFUSED)]).await;
    assert_eq!(result, Ok(()));
    assert_eq!(bodies.len(), 2);
    assert_eq!(
        bodies[0]["request"]["systemInstruction"]["parts"][1],
        json!({"text": "house rules"})
    );
    assert_eq!(
        bodies[1]["request"]["contents"],
        json!([{"role": "user", "parts": [{"text": "house rules"}, {"text": "hi"}]}])
    );

    let (result, bodies) = call(vec![(429, None, REFUSED); 9]).await;
    assert_eq!(result, Err(LlmError::Rejected));
    assert_eq!(bodies.len(), 2);
}
