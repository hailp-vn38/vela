//! Merge several host gateways behind one `ModelGateway`, routed by `provider_id`.
use crate::{GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, StreamSink};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(crate) struct GatewayRouter {
    gateways: Vec<Arc<dyn ModelGateway>>,
}

impl GatewayRouter {
    pub(crate) fn new(gateways: Vec<Arc<dyn ModelGateway>>) -> Self {
        Self { gateways }
    }

    fn owner(&self, provider_id: &str) -> Option<&Arc<dyn ModelGateway>> {
        self.gateways
            .iter()
            .find(|g| g.providers().iter().any(|p| p.id == provider_id))
    }
}

#[async_trait::async_trait]
impl ModelGateway for GatewayRouter {
    fn providers(&self) -> Vec<ModelProvider> {
        self.gateways.iter().flat_map(|g| g.providers()).collect()
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        match self.owner(&request.provider_id) {
            Some(gateway) => gateway.complete(request, cancel, sink).await,
            None => Err(GatewayError::NotConfigured),
        }
    }

    fn take_last_error_detail(&self, provider_id: &str) -> Option<String> {
        self.owner(provider_id)?.take_last_error_detail(provider_id)
    }
}
