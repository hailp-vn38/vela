//! `POST /v1/responses` through the fake provider, with real SQLite and real HTTP (seam 3).

use super::{
    Harness,
    chat_tests::{Outcome, harness_with, usage, usage_totals},
    create_key,
};
use crate::providers::{LlmError, LlmEvent, llm::ChatMessage, llm::ToolCall};
use reqwest::StatusCode;
use serde_json::{Value, json};

async fn post_responses(h: &Harness, secret: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/v1/responses", h.root))
        .bearer_auth(secret)
        .json(&body)
        .send()
        .await
        .unwrap()
}

/// `(event, data)` pairs of an SSE body, in order.
fn sse_events(body: &str) -> Vec<(String, Value)> {
    let mut events = Vec::new();
    let mut name = String::new();
    for line in body.lines() {
        if let Some(value) = line.strip_prefix("event: ") {
            name = value.to_owned();
        } else if let Some(data) = line.strip_prefix("data: ") {
            events.push((
                std::mem::take(&mut name),
                serde_json::from_str(data).unwrap(),
            ));
        }
    }
    events
}

fn weather_call() -> ToolCall {
    ToolCall {
        id: "call_1".into(),
        name: "get_weather".into(),
        arguments: json!({"city": "Hanoi"}),
    }
}

#[tokio::test]
async fn c2_responses_usage_recorded_once_non_stream() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("Hello".into()),
        usage(7, 3),
        LlmEvent::Finished,
    ])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_responses(
        &h,
        &secret,
        json!({"model": "anthropic/claude-test", "input": "hi"}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("x-request-id").is_some());
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "response");
    assert_eq!(body["status"], "completed");
    assert_eq!(body["output"][0]["content"][0]["text"], "Hello");
    assert_eq!(body["usage"]["input_tokens"], 7);

    h.api.flush_usage().await.unwrap();
    assert_eq!(
        usage_totals(&h.pool).await,
        vec![("anthropic/claude-test".into(), 1, 0, 0, 7)]
    );
}

#[tokio::test]
async fn responses_stream_frames_carry_event_names_and_sequence_numbers() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![
        LlmEvent::TextDelta("Hel".into()),
        LlmEvent::TextDelta("lo".into()),
        LlmEvent::Finished,
    ])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_responses(
        &h,
        &secret,
        json!({
            "model": "anthropic/claude-test",
            "stream": true,
            "input": "hi",
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.text().await.unwrap();
    assert!(!body.contains("[DONE]"));
    let events = sse_events(&body);

    assert_eq!(events.first().unwrap().0, "response.created");
    assert_eq!(events.last().unwrap().0, "response.completed");
    for (index, (name, data)) in events.iter().enumerate() {
        assert_eq!(&data["type"], name);
        assert_eq!(data["sequence_number"], json!(index));
    }
    let completed = &events.last().unwrap().1;
    assert_eq!(
        completed["response"]["output"][0]["content"][0]["text"],
        "Hello"
    );
}

#[tokio::test]
async fn responses_tool_call_round_trip_sends_the_function_output_back() {
    let (h, fake) = harness_with(vec![
        Outcome::Events(vec![LlmEvent::ToolCall(weather_call()), LlmEvent::Finished]),
        Outcome::Events(vec![
            LlmEvent::TextDelta("Sunny".into()),
            LlmEvent::Finished,
        ]),
    ])
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let weather_tool = json!({"type": "function", "name": "get_weather",
        "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}});

    let first: Value = post_responses(
        &h,
        &secret,
        json!({
            "model": "anthropic/claude-test",
            "input": "weather?",
            "tools": [weather_tool],
        }),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(first["output"][0]["type"], "function_call");
    assert_eq!(first["output"][0]["call_id"], "call_1");

    let second: Value = post_responses(&h, &secret, json!({
        "model": "anthropic/claude-test",
        "input": [
            {"type": "message", "role": "user", "content": "weather?"},
            {"type": "function_call", "call_id": "call_1", "name": "get_weather", "arguments": "{\"city\":\"Hanoi\"}"},
            {"type": "function_call_output", "call_id": "call_1", "output": "sunny"}
        ],
    }))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(second["output"][0]["content"][0]["text"], "Sunny");

    let requests = fake.requests.lock().unwrap();
    assert_eq!(requests[0].tools[0].name, "get_weather");
    assert!(
        requests[1]
            .messages
            .contains(&ChatMessage::AssistantToolCalls {
                calls: vec![weather_call()],
            })
    );
    assert!(requests[1].messages.contains(&ChatMessage::ToolResult {
        tool_call_id: "call_1".into(),
        content: "sunny".into(),
    }));
}

#[tokio::test]
async fn c3_responses_failure_before_first_byte_is_http_status_with_openai_error() {
    let (h, _fake) = harness_with(vec![
        Outcome::FailBefore(LlmError::RateLimited {
            retry_after_secs: Some(7),
        }),
        Outcome::FailBefore(LlmError::Rejected),
    ])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let limited = post_responses(
        &h,
        &secret,
        json!({"model": "anthropic/claude-test", "input": "a"}),
    )
    .await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.headers().get("retry-after").unwrap(), "7");
    let body: Value = limited.json().await.unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");

    let rejected = post_responses(
        &h,
        &secret,
        json!({"model": "anthropic/claude-test", "input": "b"}),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = rejected.json().await.unwrap();
    assert_eq!(body["error"]["code"], "model_unavailable");
}

#[tokio::test]
async fn c3_responses_failure_after_first_byte_is_failed_frame_with_status_200() {
    let (h, _fake) = harness_with(vec![Outcome::FailAfter(
        vec![LlmEvent::TextDelta("partial".into())],
        LlmError::Transient,
    )])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_responses(
        &h,
        &secret,
        json!({
            "model": "anthropic/claude-test",
            "stream": true,
            "input": "hi",
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let events = sse_events(&resp.text().await.unwrap());

    let (name, failed) = events.last().unwrap();
    assert_eq!(name, "response.failed");
    assert_eq!(failed["response"]["error"]["code"], "upstream_error");
}

#[tokio::test]
async fn responses_stateful_or_builtin_requests_are_400_without_calling_upstream() {
    let (h, fake) = harness_with(vec![]).await;
    let (_, secret) = create_key(&h, "machine").await;
    let cases = [
        (
            json!({"previous_response_id": "resp_1", "input": "hi"}),
            "unsupported_parameter",
            "previous_response_id",
        ),
        (
            json!({"store": true, "input": "hi"}),
            "unsupported_parameter",
            "store",
        ),
        (
            json!({"tools": [{"type": "web_search"}], "input": "hi"}),
            "unsupported_tool",
            "tools",
        ),
        (
            json!({"input": [{"type": "message", "role": "user", "content": [
                {"type": "input_image", "image_url": "https://example.test/a.png"}
            ]}]}),
            "unsupported_content",
            "input",
        ),
    ];

    for (extra, code, param) in cases {
        let mut body = json!({"model": "anthropic/claude-test"});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let resp = post_responses(&h, &secret, body).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["param"], param);
    }
    assert!(fake.requests.lock().unwrap().is_empty());
}
