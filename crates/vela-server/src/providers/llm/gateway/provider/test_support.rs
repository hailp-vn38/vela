use std::sync::Arc;

use crate::{providers::llm::LlmError, services::llm_gateway::LlmGatewayHub};

use super::{ADAPTER_NAME, LlmGatewayConfig, LlmGatewayProvider, MuseVmTransport};

impl LlmGatewayProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let mut provider = Self::with_leases_and_adapter(config, hub.leases(), ADAPTER_NAME, None)?;
        provider.hub = hub;
        Ok(provider)
    }

    pub(crate) fn with_hub_and_muse_transport(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
        muse_transport: Arc<dyn MuseVmTransport>,
    ) -> Result<Self, LlmError> {
        let mut provider = Self::with_leases_and_adapter(
            config,
            hub.leases(),
            ADAPTER_NAME,
            Some(muse_transport),
        )?;
        provider.hub = hub;
        Ok(provider)
    }
}
