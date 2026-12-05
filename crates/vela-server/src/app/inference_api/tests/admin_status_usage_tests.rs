//! Admin `status` and `usage` for the Inference API, over real HTTP and SQLite.

use super::chat_tests::{FakeLlm, Outcome};
use super::{Harness, chat_pool_model, create_key, insert_pool_model, spawn, spawn_with};
use crate::providers::{LlmEvent, LlmProvider, llm::TokenUsage};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::sync::Arc;

fn usage(input: u64, output: u64) -> LlmEvent {
    LlmEvent::Usage(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })
}

async fn admin_get(h: &Harness, path: &str) -> (StatusCode, Value) {
    let resp = reqwest::Client::new()
        .get(format!("{}/api/admin/inference-api{path}", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    let status = resp.status();
    (status, resp.json::<Value>().await.unwrap_or(Value::Null))
}

async fn chat(h: &Harness, secret: &str, model: &str) -> StatusCode {
    reqwest::Client::new()
        .post(format!("{}/v1/chat/completions", h.root))
        .bearer_auth(secret)
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn status_reports_effective_flag_base_path_and_zero_counts() {
    for enabled in [false, true] {
        let h = spawn(enabled).await;
        let (status, body) = admin_get(&h, "/status").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"]["enabled"], enabled);
        assert_eq!(body["status"]["base_path"], "/v1");
        assert_eq!(body["status"]["key_count"], 0);
        assert_eq!(body["status"]["model_count"], 0);
    }
}

#[tokio::test]
async fn status_counts_unrevoked_keys_and_exposed_models() {
    let h = spawn(true).await;
    insert_pool_model(
        &h.pool,
        "status_one",
        chat_pool_model("anthropic", "m1"),
        true,
    )
    .await;
    insert_pool_model(
        &h.pool,
        "status_two",
        chat_pool_model("anthropic", "m2"),
        true,
    )
    .await;
    let (key_a, _) = create_key(&h, "alpha").await;
    let _ = create_key(&h, "beta").await;

    let (_, body) = admin_get(&h, "/status").await;
    assert_eq!(body["status"]["key_count"], 2);
    assert_eq!(body["status"]["model_count"], 2);

    let resp = reqwest::Client::new()
        .delete(format!("{}/api/admin/inference-api/keys/{key_a}", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    let (_, body) = admin_get(&h, "/status").await;
    assert_eq!(body["status"]["key_count"], 1);
}

#[tokio::test]
async fn usage_totals_by_key_and_model_follow_http_requests() {
    let fake = FakeLlm::new(vec![
        Outcome::Events(vec![usage(7, 3), LlmEvent::Finished]),
        Outcome::Events(vec![usage(5, 1), LlmEvent::Finished]),
        Outcome::Events(vec![usage(10, 2), LlmEvent::Finished]),
    ]);
    let provider: Arc<dyn LlmProvider> = fake.clone();
    let h = spawn_with(true, Some(provider)).await;
    insert_pool_model(
        &h.pool,
        "usage_test",
        chat_pool_model("anthropic", "claude-test"),
        true,
    )
    .await;
    insert_pool_model(
        &h.pool,
        "usage_other",
        chat_pool_model("anthropic", "claude-other"),
        true,
    )
    .await;
    let (key_a, secret_a) = create_key(&h, "alpha").await;
    let (key_b, secret_b) = create_key(&h, "beta").await;
    assert_eq!(
        chat(&h, &secret_a, "anthropic/claude-test").await,
        StatusCode::OK
    );
    assert_eq!(
        chat(&h, &secret_a, "anthropic/claude-test").await,
        StatusCode::OK
    );
    assert_eq!(
        chat(&h, &secret_b, "anthropic/claude-other").await,
        StatusCode::OK
    );

    let (status, body) = admin_get(&h, "/usage?range=24h").await;
    assert_eq!(status, StatusCode::OK);
    let usage = &body["usage"];
    assert_eq!(usage["range"], "24h");
    assert_eq!(usage["bucket"], "hour");
    assert_eq!(usage["totals"]["requests"], 3);
    assert_eq!(usage["totals"]["input_tokens"], 22);
    assert_eq!(usage["totals"]["output_tokens"], 6);
    let by_key = usage["by_key"].as_array().unwrap();
    assert_eq!(by_key.len(), 2);
    assert_eq!(by_key[0]["api_key_id"], key_a);
    assert_eq!(by_key[0]["name"], "alpha");
    assert_eq!(by_key[0]["requests"], 2);
    assert_eq!(by_key[0]["revoked"], false);
    assert_eq!(by_key[1]["api_key_id"], key_b);
    let by_model = usage["by_model"].as_array().unwrap();
    assert_eq!(by_model[0]["model_id"], "anthropic/claude-test");
    assert_eq!(by_model[0]["requests"], 2);
    assert_eq!(by_model[0]["input_tokens"], 12);
    assert_eq!(by_model[1]["model_id"], "anthropic/claude-other");
    assert_eq!(by_model[1]["requests"], 1);

    let (_, body) = admin_get(&h, &format!("/usage?range=24h&key_id={key_b}")).await;
    assert_eq!(body["usage"]["totals"]["requests"], 1);
    assert_eq!(body["usage"]["by_key"].as_array().unwrap().len(), 1);
    assert_eq!(
        body["usage"]["by_model"][0]["model_id"],
        "anthropic/claude-other"
    );

    let (status, _) = admin_get(&h, "/usage?range=24h&key_id=999999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn revoked_key_keeps_its_usage_marked_revoked() {
    let fake = FakeLlm::new(vec![Outcome::Events(vec![usage(4, 1), LlmEvent::Finished])]);
    let provider: Arc<dyn LlmProvider> = fake.clone();
    let h = spawn_with(true, Some(provider)).await;
    insert_pool_model(
        &h.pool,
        "revoked_test",
        chat_pool_model("anthropic", "claude-test"),
        true,
    )
    .await;
    let (key_id, secret) = create_key(&h, "gone").await;
    assert_eq!(
        chat(&h, &secret, "anthropic/claude-test").await,
        StatusCode::OK
    );
    let resp = reqwest::Client::new()
        .delete(format!("{}/api/admin/inference-api/keys/{key_id}", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    let (_, body) = admin_get(&h, "/usage?range=7d").await;
    let by_key = body["usage"]["by_key"].as_array().unwrap();
    assert_eq!(by_key[0]["api_key_id"], key_id);
    assert_eq!(by_key[0]["revoked"], true);
    assert_eq!(by_key[0]["requests"], 1);
}

#[tokio::test]
async fn usage_series_is_gap_filled_and_defaults_follow_range() {
    let h = spawn(true).await;
    for (query, expected_len) in [
        ("/usage", 24),
        ("/usage?range=24h&bucket=hour", 24),
        ("/usage?range=7d&bucket=day", 7),
        ("/usage?range=7d&bucket=hour", 168),
        ("/usage?range=30d&bucket=day", 30),
    ] {
        let (status, body) = admin_get(&h, query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(
            body["usage"]["series"].as_array().unwrap().len(),
            expected_len,
            "{query}"
        );
    }
    let (_, body) = admin_get(&h, "/usage?range=7d").await;
    assert_eq!(body["usage"]["bucket"], "day");
    assert_eq!(body["usage"]["series"][0]["requests"], 0);
}

#[tokio::test]
async fn usage_rejects_bad_range_bucket_and_hour_bucket_over_thirty_days() {
    let h = spawn(true).await;
    let (status, body) = admin_get(&h, "/usage?range=30d&bucket=hour").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_bucket");
    let (status, body) = admin_get(&h, "/usage?range=1y").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "invalid_range");
}
