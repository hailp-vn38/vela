//! The list each vendor returns, served by a local HTTP server.

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::models::{GatewayUpstreamModel, fetch};
use crate::types::{GatewayError, GatewayVendor, OAuthTokenBundle};

/// Answers `payload` when the path matches and the bearer token and lease header are present.
async fn serve(path: &'static str, payload: Value) -> String {
    async fn answer(
        State((path, payload)): State<(&'static str, Value)>,
        uri: Uri,
        headers: HeaderMap,
        body: String,
    ) -> Response {
        if headers["authorization"] != "Bearer tok" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        assert_eq!(uri.to_string(), path);
        assert_eq!(headers["x-lease"], "1");
        if path.ends_with(":fetchAvailableModels") {
            assert_eq!(body, r#"{"project":"proj"}"#);
        }
        Json(payload).into_response()
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new().fallback(answer).with_state((path, payload));
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/v1")
}

async fn list(
    vendor: GatewayVendor,
    base_url: &str,
    token: &str,
) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
    let bundle = OAuthTokenBundle {
        access_token: token.to_owned(),
        refresh_token: None,
        upstream_oauth_token: None,
        account_context_id: Some("proj".to_owned()),
    };
    let headers = vec![("x-lease".to_owned(), "1".to_owned())];
    fetch(vendor, base_url, &bundle, headers).await
}

fn expected(id: &str, name: &str, context: Option<u64>, max: Option<u64>) -> GatewayUpstreamModel {
    GatewayUpstreamModel {
        model: id.to_owned(),
        display_name: name.to_owned(),
        context_limit_tokens: context,
        max_tokens: max,
    }
}

#[tokio::test]
async fn upstream_models_reads_anthropic_list() {
    let base = serve(
        "/v1/models?limit=1000",
        json!({ "data": [{ "id": "claude-a", "display_name": "Claude A" }, { "id": "claude-b" }] }),
    )
    .await;
    assert_eq!(
        list(GatewayVendor::Anthropic, &base, "tok").await.unwrap(),
        [
            expected("claude-a", "Claude A", None, None),
            expected("claude-b", "claude-b", None, None),
        ]
    );
}

#[tokio::test]
async fn upstream_models_reads_codex_list_without_hidden_models() {
    let base = serve(
        "/v1/models?client_version=0.159.0",
        json!({ "models": [
            { "slug": "gpt-a", "display_name": "GPT A", "visibility": "list", "context_window": 272000 },
            { "slug": "gpt-hidden", "visibility": "hide" },
        ] }),
    )
    .await;
    assert_eq!(
        list(GatewayVendor::OpenaiCodex, &base, "tok")
            .await
            .unwrap(),
        [expected("gpt-a", "GPT A", Some(272_000), None)]
    );
}

#[tokio::test]
async fn upstream_models_reads_copilot_chat_models() {
    let base = serve(
        "/v1/models",
        json!({ "data": [
            { "id": "gpt-a", "name": "GPT A", "model_picker_enabled": true, "capabilities": {
                "type": "chat",
                "limits": { "max_context_window_tokens": 128000, "max_output_tokens": 16384 },
            } },
            { "id": "embed", "capabilities": { "type": "embeddings" } },
            { "id": "old", "model_picker_enabled": false, "capabilities": { "type": "chat" } },
        ] }),
    )
    .await;
    assert_eq!(
        list(GatewayVendor::GithubCopilot, &base, "tok")
            .await
            .unwrap(),
        [expected("gpt-a", "GPT A", Some(128_000), Some(16_384))]
    );
}

#[tokio::test]
async fn upstream_models_reads_gemini_map_without_internal_models() {
    let base = serve(
        "/v1:fetchAvailableModels",
        json!({ "models": {
            "gemini-a": { "displayName": "Gemini A", "maxTokens": 1048576, "maxOutputTokens": 65535 },
            "tab_internal": { "isInternal": true },
        } }),
    )
    .await;
    assert_eq!(
        list(GatewayVendor::Gemini, &base, "tok").await.unwrap(),
        [expected(
            "gemini-a",
            "Gemini A",
            Some(1_048_576),
            Some(65_535)
        )]
    );
}

#[tokio::test]
async fn upstream_models_reports_rejected_token_and_unexpected_payload() {
    let base = serve("/v1/models", json!({ "unexpected": true })).await;
    assert_eq!(
        list(GatewayVendor::GithubCopilot, &base, "bad").await,
        Err(GatewayError::AccountReauthRequired)
    );
    assert_eq!(
        list(GatewayVendor::GithubCopilot, &base, "tok").await,
        Err(GatewayError::OAuthExchangeFailed(
            "github_copilot_models_unexpected_payload".to_owned()
        ))
    );
}
