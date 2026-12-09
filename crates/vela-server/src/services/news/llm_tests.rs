use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use orchestrator::{
    GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, ModelRole, ModelUsage,
    StreamSink,
};
use tokio_util::sync::CancellationToken;

use super::{NewsLlm, choices_from};
use crate::services::task_flow::model_gateway::ChatModel;

#[derive(Clone)]
struct FakeGateway {
    seen: Arc<Mutex<Vec<ModelRequest>>>,
    result: Result<ModelResponse, GatewayError>,
}

impl FakeGateway {
    fn returning(text: &str) -> Self {
        Self {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: Ok(ModelResponse {
                text: text.into(),
                finish_reason: "stop".into(),
                tool_calls: Vec::new(),
                usage: Some(ModelUsage::new(4, 2)),
            }),
        }
    }

    fn failing(error: GatewayError) -> Self {
        Self {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: Err(error),
        }
    }
}

#[async_trait]
impl ModelGateway for FakeGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("config:llm:primary", "test-fingerprint")]
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        _cancel: &CancellationToken,
        _sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.seen.lock().unwrap().push(request.clone());
        self.result.clone()
    }
}

fn models() -> Vec<ChatModel> {
    vec![
        ChatModel {
            provider_ref: "config:llm:primary".into(),
            name: "Primary".into(),
            model: "primary-model".into(),
        },
        ChatModel {
            provider_ref: "db-backup".into(),
            name: "Backup from database".into(),
            model: "backup-model".into(),
        },
    ]
}

fn news_llm(gateway: &FakeGateway) -> NewsLlm {
    NewsLlm::with_models(
        Arc::new(gateway.clone()),
        Arc::new(models),
        "config:llm:primary".into(),
    )
}

#[test]
fn choices_mark_the_server_default() {
    let choices = choices_from(models(), "config:llm:primary");
    assert_eq!(choices.len(), 2);
    assert!(choices[0].is_default);
    assert_eq!(choices[1].key, "db-backup");
    assert!(!choices[1].is_default);
}

#[tokio::test]
async fn news_llm_passes_system_and_user_and_returns_text_verbatim() {
    let gateway = FakeGateway::returning("  translated text\n");
    let llm = news_llm(&gateway);

    let result = news::Llm::complete(&llm, "", "System prompt", "User prompt")
        .await
        .unwrap();

    assert_eq!(result, "  translated text\n");
    let requests = gateway.seen.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].provider_id, "config:llm:primary");
    assert_eq!(requests[0].model_id, "primary-model");
    assert_eq!(requests[0].system, "System prompt");
    assert_eq!(requests[0].messages.len(), 1);
    assert_eq!(requests[0].messages[0].role, ModelRole::User);
    assert_eq!(requests[0].messages[0].text, "User prompt");
    assert!(requests[0].tools.is_empty());
}

#[tokio::test]
async fn news_llm_uses_the_selected_provider_and_rejects_unknown_keys() {
    let gateway = FakeGateway::returning("ok");
    let llm = news_llm(&gateway);

    news::Llm::complete(&llm, "db-backup", "System", "User")
        .await
        .unwrap();
    let error = news::Llm::complete(&llm, "missing", "System", "User")
        .await
        .unwrap_err();

    let requests = gateway.seen.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].provider_id, "db-backup");
    assert_eq!(requests[0].model_id, "backup-model");
    assert!(error.0.contains("missing"));
}

#[tokio::test]
async fn news_llm_maps_gateway_errors_to_sanitized_llm_errors() {
    let gateway = FakeGateway::failing(GatewayError::Auth);
    let llm = news_llm(&gateway);

    let error = news::Llm::complete(&llm, "", "System prompt", "User prompt")
        .await
        .unwrap_err();

    assert_eq!(error.0, "the provider rejected the configured credentials");
}
