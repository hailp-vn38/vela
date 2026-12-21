//! An upstream answer cut before `Finished` is never returned as complete: before the first event
//! it is an HTTP error, and after it an error frame ends the stream.

use super::chat_tests::{Outcome, harness_with, post_chat, sse_payloads};
use super::create_key;
use crate::providers::LlmEvent;
use reqwest::StatusCode;
use serde_json::{Value, json};

fn turn(stream: bool) -> Value {
    json!({
        "model": "cc/claude-test",
        "stream": stream,
        "messages": [{"role": "user", "content": "hi"}],
    })
}

#[tokio::test]
async fn a_stream_cut_after_text_ends_with_an_error_frame_not_a_stop() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![LlmEvent::TextDelta(
        "partial".into(),
    )])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, turn(true)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let payloads = sse_payloads(&resp.text().await.unwrap());

    let error: Value = serde_json::from_str(&payloads[payloads.len() - 2]).unwrap();
    assert_eq!(error["error"]["code"], "upstream_error");
    assert_eq!(payloads.last().unwrap(), "[DONE]");
    assert!(
        payloads.iter().all(|payload| !payload.contains("\"stop\"")),
        "a cut answer must not report finish_reason stop: {payloads:?}"
    );
}

#[tokio::test]
async fn a_stream_cut_before_any_event_is_a_502() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![])]).await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, turn(true)).await;

    assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["code"], "upstream_error");
}

#[tokio::test]
async fn a_cut_answer_without_streaming_is_a_502_not_a_complete_object() {
    let (h, _fake) = harness_with(vec![Outcome::Events(vec![LlmEvent::TextDelta(
        "partial".into(),
    )])])
    .await;
    let (_, secret) = create_key(&h, "machine").await;

    let resp = post_chat(&h, &secret, turn(false)).await;

    assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["code"], "upstream_error");
}
