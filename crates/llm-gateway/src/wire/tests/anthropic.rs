use std::sync::Arc;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use llm_types::{LlmError, LlmEvent, LlmRequest};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

#[tokio::test]
async fn llm_gateway_provider_streams_anthropic_and_rotates_on_429_without_retry() {
    let hub = create_test_hub().await;

    let ch1 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude #1".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch1");
    let acc1 = hub
        .complete_oauth_login(
            &ch1.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "code_1".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        crate::UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("set acc1 priority 10 so it is deterministically first in pool");

    let ch2 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Claude #2".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch2");
    let _acc2 = hub
        .complete_oauth_login(
            &ch2.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "code_2".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc2");

    let rate_limit_token = "Bearer tok_anthropic_code_1".to_string();
    let app = Router::new()
        .route(
            "/v1/messages",
            post(
                |State(rl_tok): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let beta = headers
                        .get("anthropic-beta")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(beta, "oauth-2025-04-20");

                    if auth == rl_tok {
                        return (
                            StatusCode::TOO_MANY_REQUESTS,
                            [("retry-after", "60")],
                            "rate limited",
                        )
                            .into_response();
                    }
                    let sse = concat!(
                        "event: message_start\n",
                        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":31,\"cache_read_input_tokens\":12}}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Xin chào \"}}\n\n",
                        "event: content_block_delta\n",
                        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"từ Claude!\"}}\n\n",
                        "event: message_delta\n",
                        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n",
                        "event: message_stop\n",
                        "data: {\"type\":\"message_stop\"}\n\n"
                    );
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(rate_limit_token);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        max_tokens: Some(512),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &cfg);

    // Call #1 hits acc1 -> 429 Too Many Requests -> marks acc1 in Cooldown AND automatically retries on acc2 within the same call
    let mut stream = provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("first call automatically fails over from acc1 (429) to acc2");
    let mut collected = String::new();
    let mut usage_events = Vec::new();
    let mut finished = false;
    while let Some(ev) = stream.next().await {
        match ev.expect("event") {
            LlmEvent::TextDelta(delta) => collected.push_str(&delta),
            LlmEvent::Usage(usage) => usage_events.push(usage),
            LlmEvent::Finished => {
                finished = true;
                break;
            }
            _ => {}
        }
    }
    assert_eq!(collected, "Xin chào từ Claude!");
    assert!(finished, "usage must precede Finished");
    assert_eq!(usage_events.len(), 1);
    assert_eq!(usage_events[0].input_tokens, 31);
    assert_eq!(usage_events[0].output_tokens, 7);
    assert_eq!(usage_events[0].cached_input_tokens, Some(12));
    assert_eq!(usage_events[0].reasoning_tokens, None);

    let views = hub
        .list_accounts(Some(GatewayVendor::Anthropic))
        .await
        .expect("list");
    let view1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .expect("view1");
    assert!(view1.cooldown_remaining_secs > 0);
}

#[tokio::test]
async fn llm_gateway_vision_pool_preserves_rate_limited_after_all_accounts() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let hub = create_test_hub().await;
    for (label, code) in [
        ("Vision pool #1", "vision_pool_1"),
        ("Vision pool #2", "vision_pool_2"),
    ] {
        let challenge = hub
            .start_oauth_login(StartOAuthLoginRequest {
                vendor: GatewayVendor::Anthropic,
                label: label.to_owned(),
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

    let calls = Arc::new(AtomicUsize::new(0));
    let route_calls = Arc::clone(&calls);
    let app = Router::new()
        .route(
            "/v1/messages",
            post(move |State(calls): State<Arc<AtomicUsize>>| async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", "30")],
                    "rate limited",
                )
            }),
        )
        .with_state(route_calls);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let config = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Anthropic),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        max_tokens: Some(256),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &config);

    let error = provider
        .vision("describe this", &[1, 2, 3], "image/png")
        .await
        .expect_err("both accounts are rate limited");
    assert!(matches!(
        error,
        LlmError::RateLimited {
            retry_after_secs: Some(30)
        }
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn llm_gateway_vision_account_reauth_maps_to_unauthorized() {
    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Anthropic,
            label: "Vision reauth account".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Anthropic login");
    let account = hub
        .complete_oauth_login(
            &challenge.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "vision_reauth_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete Anthropic login");
    hub.report_outcome(
        &account.account_key,
        crate::GatewayCallOutcome::Unauthorized,
    );

    let config = WireConfig {
        gateway_binding: GatewayBinding::Account(account.account_key),
        model: "claude-sonnet-4-20250514".to_owned(),
        base_url: None,
        max_tokens: Some(256),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &config);

    let error = provider
        .vision("describe this", &[1, 2, 3], "image/png")
        .await
        .expect_err("account requires reauthentication");
    assert!(matches!(error, LlmError::Unauthorized));
}
