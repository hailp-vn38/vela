use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use orchestrator::{
    GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, ModelRole, ModelUsage,
    StreamSink,
};
use tokio_util::sync::CancellationToken;

use super::NewsLlm;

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
        vec![ModelProvider::new("news-provider", "test-fingerprint")]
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

#[tokio::test]
async fn news_llm_passes_system_and_user_and_returns_text_verbatim() {
    let gateway = FakeGateway::returning("  translated text\n");
    let llm = NewsLlm::new(Arc::new(gateway.clone()), "news-provider", "news-model");

    let result = news::Llm::complete(&llm, "System prompt", "User prompt")
        .await
        .unwrap();

    assert_eq!(result, "  translated text\n");
    let requests = gateway.seen.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].provider_id, "news-provider");
    assert_eq!(requests[0].model_id, "news-model");
    assert_eq!(requests[0].system, "System prompt");
    assert_eq!(requests[0].messages.len(), 1);
    assert_eq!(requests[0].messages[0].role, ModelRole::User);
    assert_eq!(requests[0].messages[0].text, "User prompt");
    assert!(requests[0].tools.is_empty());
}

#[tokio::test]
async fn news_llm_maps_gateway_errors_to_sanitized_llm_errors() {
    let gateway = FakeGateway::failing(GatewayError::Auth);
    let llm = NewsLlm::new(Arc::new(gateway), "news-provider", "news-model");

    let error = news::Llm::complete(&llm, "System prompt", "User prompt")
        .await
        .unwrap_err();

    assert_eq!(error.0, "the provider rejected the configured credentials");
}
