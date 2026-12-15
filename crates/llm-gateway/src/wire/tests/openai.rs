use std::sync::Arc;

use axum::{Router, extract::State, http::StatusCode, routing::post};
use futures_util::StreamExt;
use llm_types::{LlmEvent, LlmRequest};
use tokio::net::TcpListener;
use url::Url;

use crate::{GatewayBinding, GatewayVendor, StartOAuthLoginRequest};

use super::{WireConfig, WireHarness};

#[tokio::test]
async fn llm_gateway_openai_llm_stream_usage_is_reported_once_and_missing_usage_stays_unknown() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (hub, fakes, _pool) = crate::tests::test_hub_with_fakes().await;
    let copilot_fake = fakes
        .get(&GatewayVendor::GithubCopilot)
        .expect("copilot fake driver");
    copilot_fake.set_device_ready(true);
    let challenge = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::GithubCopilot,
            label: "Copilot usage fixture".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("start Copilot device login");
    hub.poll_oauth_login(&challenge.session_id)
        .await
        .expect("complete Copilot device login");

    let calls = Arc::new(AtomicUsize::new(0));
    let route_calls = Arc::clone(&calls);
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(move |State(calls): State<Arc<AtomicUsize>>, body: axum::body::Bytes| async move {
                let request: serde_json::Value = serde_json::from_slice(&body).expect("request JSON");
                assert_eq!(request["stream_options"]["include_usage"], true);
                let call = calls.fetch_add(1, Ordering::SeqCst);
                let sse = if call == 0 {
                    concat!(
                        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":24,\"completion_tokens\":6,\"prompt_tokens_details\":{\"cached_tokens\":8},\"completion_tokens_details\":{\"reasoning_tokens\":2}}}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                (StatusCode::OK, [("content-type", "text/event-stream")], sse)
            }),
        )
        .with_state(route_calls);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let config = WireConfig {
        gateway_binding: GatewayBinding::Pool(GatewayVendor::GithubCopilot),
        model: "gpt-4o".to_owned(),
        base_url: Some(Url::parse(&format!("http://{addr}/v1")).expect("url")),
        max_tokens: Some(256),
        reasoning_effort: None,
        temperature_percent: None,
    };
    let provider = WireHarness::new(&hub, &config);

    let mut measured = provider
        .stream(LlmRequest::text_turn("measured request".to_owned()))
        .await
        .expect("open measured stream");
    let mut usages = Vec::new();
    while let Some(event) = measured.next().await {
        match event.expect("measured stream event") {
            LlmEvent::Usage(usage) => usages.push(usage),
            LlmEvent::Finished => break,
            _ => {}
        }
    }
    assert_eq!(usages.len(), 1);
    assert_eq!(usages[0].input_tokens, 24);
    assert_eq!(usages[0].output_tokens, 6);
    assert_eq!(usages[0].cached_input_tokens, Some(8));
    assert_eq!(usages[0].reasoning_tokens, Some(2));

    let mut unknown = provider
        .stream(LlmRequest::text_turn("unknown request".to_owned()))
        .await
        .expect("open stream without usage");
    let mut unknown_usage_count = 0;
    while let Some(event) = unknown.next().await {
        if matches!(event.expect("unknown stream event"), LlmEvent::Usage(_)) {
            unknown_usage_count += 1;
        }
    }
    assert_eq!(unknown_usage_count, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
