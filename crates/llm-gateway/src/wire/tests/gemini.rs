use std::sync::Arc;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use futures_util::StreamExt;
use llm_types::{LlmEvent, LlmRequest};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, OAuthCallbackSubmission, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness, create_test_hub};

#[tokio::test]
async fn llm_gateway_gemini_antigravity_streams_tools_vision_and_auto_refreshes_on_401() {
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::GatewayAccountStatus;
    use llm_types::{ChatMessage, LlmOutput, ToolDefinition};

    let hub = create_test_hub().await;
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "LamPhucHai03".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start gemini oauth");
    let acc = hub
        .complete_oauth_login(
            &ch.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gemini_initial_code".to_owned(),
                state: None,
            },
        )
        .await
        .expect("complete gemini oauth");

    let stream_calls = Arc::new(AtomicUsize::new(0));
    let stream_calls_clone = Arc::clone(&stream_calls);

    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let calls = Arc::clone(&stream_calls_clone);
                async move {
                    let call_no = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let ua = headers
                        .get("user-agent")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    assert_eq!(ua, "antigravity/hub/2.33.0 darwin/arm64");
                    assert!(
                        headers.get("x-goog-cloud-project").is_none(),
                        "internal project header must not be leaked to upstream"
                    );

                    // Simulate initial token expired (401) -> LlmGatewayProvider must auto-refresh via hub and retry!
                    if auth == "Bearer tok_gemini_gemini_initial_code" {
                        assert_eq!(call_no, 1);
                        return (StatusCode::UNAUTHORIZED, "token expired").into_response();
                    }
                    assert_eq!(auth, "Bearer tok_refreshed_gemini_1");

                    let payload: Value =
                        serde_json::from_slice(&body).expect("antigravity envelope json");
                    assert_eq!(
                        payload.get("project").and_then(Value::as_str),
                        Some("proj_gemini_test")
                    );
                    assert_eq!(
                        payload.get("model").and_then(Value::as_str),
                        Some("gemini-3.8-flash-medium")
                    );
                    assert_eq!(
                        payload.get("userAgent").and_then(Value::as_str),
                        Some("antigravity")
                    );
                    let req_obj = payload.get("request").expect("request object");
                    assert_eq!(
                        req_obj
                            .get("generationConfig")
                            .and_then(|g| g.get("thinkingConfig"))
                            .and_then(|t| t.get("thinkingLevel"))
                            .and_then(Value::as_str),
                        Some("medium")
                    );
                    assert_eq!(
                        req_obj
                            .get("generationConfig")
                            .and_then(|g| g.get("thinkingConfig"))
                            .and_then(|t| t.get("includeThoughts"))
                            .and_then(Value::as_bool),
                        Some(true)
                    );
                    assert!(
                        req_obj
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .is_some_and(|s| s.starts_with('-'))
                    );
                    let request_id = payload["requestId"].as_str().expect("request id");
                    let id_parts: Vec<&str> = request_id.split('/').collect();
                    assert_eq!(id_parts[4], "1");
                    assert_eq!(
                        req_obj["labels"],
                        json!({
                            "last_step_index": "0",
                            "trajectory_id": id_parts[3],
                            "used_claude": "false",
                            "used_claude_conservative": "false",
                        })
                    );
                    assert_eq!(
                        headers.get("accept").and_then(|v| v.to_str().ok()),
                        Some("text/event-stream")
                    );
                    assert_eq!(req_obj["generationConfig"]["maxOutputTokens"], 64_000);
                    assert!(req_obj["generationConfig"].get("temperature").is_some());
                    assert!(payload.get("requestType").is_none());
                    assert!(req_obj.get("systemInstruction").is_some());
                    assert!(req_obj.get("tools").is_some());

                    let sse_with_usage = concat!(
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"internal thinking...\",\"thought\":true}]}}]}}\n\n",
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Xin chào từ \"}]}}]}}\n\n",
                        "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Gemini 3.8 Flash!\"},{\"functionCall\":{\"id\":\"call_order_1\",\"name\":\"lookup_order\",\"args\":{\"order_id\":\"ORD-99\"}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":52,\"candidatesTokenCount\":11,\"cachedContentTokenCount\":20,\"thoughtsTokenCount\":3}}}\n\n"
                    );
                    let sse_without_usage = "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Xin chào từ Gemini 3.8 Flash!\"}]},\"finishReason\":\"STOP\"}]}}\n\n";
                    let sse = if call_no == 2 {
                        sse_with_usage
                    } else {
                        sse_without_usage
                    };
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/v1internal:generateContent",
            post(|headers: HeaderMap, body: axum::body::Bytes| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(auth, "Bearer tok_refreshed_gemini_1");
                assert_ne!(
                    headers.get("accept").and_then(|v| v.to_str().ok()),
                    Some("application/json")
                );
                let payload: Value = serde_json::from_slice(&body).expect("vision json");
                assert_eq!(
                    payload.get("model").and_then(Value::as_str),
                    Some("gemini-3.8-flash-medium")
                );
                axum::Json(json!({
                    "response": {
                        "candidates": [
                            {
                                "content": {
                                    "role": "model",
                                    "parts": [
                                        { "text": "Ảnh hợp lệ từ Gemini Vision" }
                                    ]
                                }
                            }
                        ]
                    }
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
        model: "Gemini-3.8-flash".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1internal")).expect("url")),
        max_tokens: Some(65_000),
        reasoning_effort: None,
        temperature_percent: Some(70),
    };
    let provider = WireHarness::new(&hub, &cfg);

    let mut stream = provider
        .stream(LlmRequest {
            messages: vec![
                ChatMessage::System {
                    content: "Bạn là trợ lý AI.".to_owned(),
                },
                ChatMessage::User {
                    content: "Kiểm tra đơn ORD-99".to_owned(),
                },
            ],
            tools: vec![ToolDefinition {
                name: "lookup_order".to_owned(),
                description: "Tra cứu đơn hàng".to_owned(),
                parameters: json!({"type": "object"}),
            }],

            generation: None,
            usage_source: llm_types::UsageSource::Other,
        })
        .await
        .expect("stream succeeds after reactive 401 token refresh");

    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut usage_events = Vec::new();
    while let Some(ev) = stream.next().await {
        match ev.expect("stream event") {
            LlmEvent::Activity => {}
            LlmEvent::TextDelta(delta) => text.push_str(&delta),
            LlmEvent::ToolCall(tc) => tool_calls.push(tc),
            LlmEvent::Usage(usage) => usage_events.push(usage),
            LlmEvent::Finished => break,
        }
    }
    assert_eq!(text, "Xin chào từ Gemini 3.8 Flash!");
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].id, "call_order_1");
    assert_eq!(tool_calls[0].name, "lookup_order");
    assert_eq!(tool_calls[0].arguments, json!({"order_id": "ORD-99"}));
    assert_eq!(usage_events.len(), 1);
    assert_eq!(usage_events[0].input_tokens, 52);
    assert_eq!(usage_events[0].output_tokens, 11);
    assert_eq!(usage_events[0].cached_input_tokens, Some(20));
    assert_eq!(usage_events[0].reasoning_tokens, Some(3));
    assert_eq!(stream_calls.load(Ordering::SeqCst), 2);

    let mut stream_without_usage = provider
        .stream(LlmRequest {
            messages: vec![
                ChatMessage::System {
                    content: "Bạn là trợ lý AI.".to_owned(),
                },
                ChatMessage::User {
                    content: "no metadata".to_owned(),
                },
            ],
            tools: vec![ToolDefinition {
                name: "lookup_order".to_owned(),
                description: "Tra cứu đơn hàng".to_owned(),
                parameters: json!({"type": "object"}),
            }],

            generation: None,
            usage_source: llm_types::UsageSource::Other,
        })
        .await
        .expect("second Gemini stream");
    let mut second_usage_count = 0;
    while let Some(event) = stream_without_usage.next().await {
        if matches!(event.expect("event"), LlmEvent::Usage(_)) {
            second_usage_count += 1;
        }
    }
    assert_eq!(second_usage_count, 0, "absent metadata remains unknown");
    assert_eq!(stream_calls.load(Ordering::SeqCst), 3);

    // Account must remain Active (not ReauthRequired) after reactive token refresh succeeded
    let views = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list accounts");
    let view = views
        .iter()
        .find(|a| a.account_key == acc.account_key)
        .expect("gemini account");
    assert_eq!(view.status, GatewayAccountStatus::Active);

    // Verify Vision execution via v1internal:generateContent
    let vision_out = provider
        .vision("Mô tả ảnh", &[1, 2, 3, 4], "image/png")
        .await
        .expect("gemini vision");
    assert_eq!(
        vision_out,
        LlmOutput::Text("Ảnh hợp lệ từ Gemini Vision".to_owned())
    );
}

#[tokio::test]
async fn llm_gateway_gemini_403_does_not_mark_upstream_unauthorized_and_pool_fails_over() {
    use crate::{GatewayAccountStatus, GatewayCallOutcome, UpdateGatewayAccountPatch};

    let hub = create_test_hub().await;

    let ch1 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "Gemini Pro (Unverified)".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch1");
    let acc1 = hub
        .complete_oauth_login(
            &ch1.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gem_code_1".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("set acc1 priority 10");

    let ch2 = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "Gemini Plus (Verified)".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("ch2");
    let acc2 = hub
        .complete_oauth_login(
            &ch2.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "gem_code_2".to_owned(),
                state: None,
            },
        )
        .await
        .expect("acc2");

    let forbidden_tok = "Bearer tok_gemini_gem_code_1".to_string();
    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(
                |State(bad_tok): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if auth == bad_tok {
                        return (
                            StatusCode::FORBIDDEN,
                            [("content-type", "application/json")],
                            r#"{"error":{"code":403,"message":"Verify your account to continue.","status":"PERMISSION_DENIED"}}"#,
                        )
                            .into_response();
                    }
                    let sse = "data: {\"response\":{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Phản hồi từ tài khoản thứ hai\"}]}}]}}\n\ndata: [DONE]\n\n";
                    (
                        StatusCode::OK,
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                        .into_response()
                },
            ),
        )
        .with_state(forbidden_tok);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Direct account call to acc1 (403 PERMISSION_DENIED) must return Rejected WITHOUT marking acc1 as ReauthRequired / upstream_unauthorized
    let direct_cfg = WireConfig {
        gateway_binding: GatewayBinding::Account(acc1.account_key.clone()),
        model: "gemini-3.8-flash-medium".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}")).expect("url")),
        max_tokens: Some(512),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let direct_provider = WireHarness::new(&hub, &direct_cfg);
    let err = match direct_provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
    {
        Ok(_) => panic!("403 account should reject"),
        Err(e) => e,
    };
    assert_eq!(err, llm_types::LlmError::Rejected);

    let views = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list");
    let v1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .expect("v1");
    assert_eq!(v1.status, GatewayAccountStatus::Active);
    assert_eq!(v1.last_error, None);

    // 2. Pool call (`pool:gemini`) hits acc1 (403) and automatically fails over to acc2 (200 OK)
    let pool_cfg = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
        model: "gemini-3.8-flash-medium".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}")).expect("url")),
        max_tokens: Some(512),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let pool_provider = WireHarness::new(&hub, &pool_cfg);
    let mut stream = pool_provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("pool fails over from 403 acc1 to acc2");
    let mut out = String::new();
    while let Some(ev) = stream.next().await {
        match ev.expect("ev") {
            LlmEvent::TextDelta(d) => out.push_str(&d),
            LlmEvent::Finished => break,
            _ => {}
        }
    }
    assert_eq!(out, "Phản hồi từ tài khoản thứ hai");

    // 3. Account Health remains reauth-required until a credential change or explicit Admin action.
    hub.report_outcome(&acc1.account_key, GatewayCallOutcome::Unauthorized);
    let disabled_view = hub
        .update_account(
            &acc1.account_key,
            UpdateGatewayAccountPatch {
                label: None,
                enabled: Some(false),
                priority: None,
            },
        )
        .await
        .expect("disable acc1");
    assert_eq!(disabled_view.status, GatewayAccountStatus::Disabled);
    assert_eq!(disabled_view.last_error, None);
    let enabled_view = hub
        .update_account(
            &acc1.account_key,
            UpdateGatewayAccountPatch {
                label: None,
                enabled: Some(true),
                priority: None,
            },
        )
        .await
        .expect("enable acc1 clears observed unauthorized");
    assert_eq!(enabled_view.status, GatewayAccountStatus::Active);
    assert_eq!(enabled_view.last_error, None);

    hub.report_outcome(&acc2.account_key, GatewayCallOutcome::Unauthorized);
    let _quota = hub
        .get_account_quota(&acc2.account_key, true)
        .await
        .expect("quota fetch succeeds");
    let views_after = hub
        .list_accounts(Some(GatewayVendor::Gemini))
        .await
        .expect("list after");
    let v2_after = views_after
        .iter()
        .find(|a| a.account_key == acc2.account_key)
        .expect("v2");
    assert_eq!(v2_after.status, GatewayAccountStatus::ReauthRequired);
    assert_eq!(
        v2_after.last_error.as_deref(),
        Some("upstream_unauthorized")
    );

    let cleared_view = hub
        .clear_cooldown(&acc2.account_key)
        .await
        .expect("explicit Admin clear resets Account Health");
    assert_eq!(cleared_view.status, GatewayAccountStatus::Active);
    assert_eq!(cleared_view.last_error, None);
}

#[tokio::test]
async fn llm_gateway_gemini_returns_the_tool_call_signature_with_the_tool_result() {
    use std::sync::Mutex;

    use llm_types::ChatMessage;
    use serde_json::{Value, json};

    let hub = create_test_hub().await;
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::Gemini,
            label: "signature".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start gemini oauth");
    hub.complete_oauth_login(
        &challenge.session_id,
        OAuthCallbackSubmission {
            callback_url_or_code: "signature_code".to_owned(),
            state: None,
        },
    )
    .await
    .expect("complete gemini oauth");

    let bodies = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new()
        .route(
            "/v1internal:streamGenerateContent",
            post(
                |State(bodies): State<Arc<Mutex<Vec<Value>>>>, body: axum::body::Bytes| async move {
                    bodies
                        .lock()
                        .expect("bodies")
                        .push(serde_json::from_slice(&body).expect("envelope json"));
                    let event = json!({"response": {"candidates": [{
                        "content": {"role": "model", "parts": [
                            {
                                "functionCall": {"id": "c1", "name": "list", "args": {}},
                                "thoughtSignature": "c2lnbmF0dXJl",
                            },
                            {"functionCall": {"id": "c2", "name": "list", "args": {}}},
                        ]},
                        "finishReason": "STOP",
                    }]}});
                    (
                        [("content-type", "text/event-stream")],
                        format!("data: {event}\n\n"),
                    )
                },
            ),
        )
        .with_state(Arc::clone(&bodies));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let provider = WireHarness::new(
        &hub,
        &WireConfig {
            gateway_binding: GatewayBinding::Pool(GatewayVendor::Gemini),
            model: "gemini-4-hydrogen-medium".to_owned(),
            base_url: Some(Url::parse(&format!("http://{addr}/v1internal")).expect("url")),
            max_tokens: Some(1000),
            reasoning_effort: None,
            temperature_percent: Some(70),
        },
    );

    let mut request = LlmRequest::text_turn("list".to_owned());
    let mut stream = provider.stream(request.clone()).await.expect("first round");
    let mut calls = Vec::new();
    while let Some(event) = stream.next().await {
        if let LlmEvent::ToolCall(call) = event.expect("event") {
            calls.push(call);
        }
    }
    request
        .messages
        .push(ChatMessage::AssistantToolCalls { calls });
    for id in ["c1", "c2"] {
        request.messages.push(ChatMessage::ToolResult {
            tool_call_id: id.to_owned(),
            content: "{}".to_owned(),
        });
    }
    request.messages.push(ChatMessage::User {
        content: "and now?".to_owned(),
    });
    let _ = provider.stream(request).await.expect("second round");

    let bodies = bodies.lock().expect("bodies");
    let parts = &bodies[1]["request"]["contents"][1]["parts"];
    assert_eq!(parts[0]["thoughtSignature"], "c2lnbmF0dXJl");
    assert!(
        parts[1].get("thoughtSignature").is_none(),
        "a call without a signature is sent back without one"
    );
    let last_turn = bodies[1]["request"]["contents"][2]["parts"]
        .as_array()
        .expect("last turn");
    assert_eq!(last_turn[0]["text"], "and now?");
    assert_eq!(last_turn[1]["functionResponse"]["id"], "c1");
    assert_eq!(last_turn[2]["functionResponse"]["id"], "c2");
    assert!(
        bodies[1]["request"]["generationConfig"]
            .get("temperature")
            .is_none(),
        "Gemini 4 rejects sampling parameters"
    );
    assert_eq!(
        bodies[0]["request"]["sessionId"], bodies[1]["request"]["sessionId"],
        "one conversation keeps one session"
    );
}
