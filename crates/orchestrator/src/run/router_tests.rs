use super::router::GatewayRouter;
use crate::{
    GatewayError, ModelGateway, ModelParams, ModelProvider, ModelRequest, ModelResponse, StreamSink,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

struct Named(&'static str);
#[async_trait::async_trait]
impl ModelGateway for Named {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new(self.0, "fp")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        Ok(ModelResponse {
            text: self.0.into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
    fn take_last_error_detail(&self, provider_id: &str) -> Option<String> {
        (provider_id == self.0).then(|| format!("detail:{}", self.0))
    }
}

fn request(provider: &str) -> ModelRequest {
    ModelRequest {
        provider_id: provider.into(),
        model_id: "m".into(),
        system: String::new(),
        messages: vec![],
        tools: vec![],
        params: ModelParams::default(),
        limits: crate::RequestLimits::uniform(std::time::Duration::from_secs(1)),
    }
}

fn router() -> GatewayRouter {
    GatewayRouter::new(vec![Arc::new(Named("a")), Arc::new(Named("b"))])
}

#[tokio::test]
async fn router_dispatches_by_provider_id() {
    let router = router();
    let sink = |_| {};
    let token = CancellationToken::new();
    for id in ["a", "b"] {
        let response = router.complete(&request(id), &token, &sink).await.unwrap();
        assert_eq!(response.text, id);
    }
    let missing = router.complete(&request("c"), &token, &sink).await;
    assert_eq!(missing.unwrap_err(), GatewayError::NotConfigured);
}

#[test]
fn router_lists_all_providers_and_routes_error_detail() {
    let router = router();
    let ids: Vec<_> = router.providers().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(
        router.take_last_error_detail("b").as_deref(),
        Some("detail:b")
    );
    assert_eq!(router.take_last_error_detail("c"), None);
}
