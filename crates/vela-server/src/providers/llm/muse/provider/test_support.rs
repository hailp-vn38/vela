//! Muse constructors over a hub, for the Muse provider tests.

use std::sync::Arc;

use super::MuseProvider;
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{LlmError, muse::client::MuseVmTransport},
};
use ::llm_gateway::LlmGatewayHub;

const ADAPTER_NAME: &str = "gateway";

impl MuseProvider {
    pub(crate) fn with_hub(
        config: &GatewayModelConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let mut provider = Self::new(
            config,
            hub.leases(),
            ADAPTER_NAME,
            None,
            Arc::clone(&ProviderBuildContext::from_hub(&hub).persist_muse_runtime_credential),
        )?;
        provider.hub = Some(hub);
        Ok(provider)
    }

    pub(crate) fn with_hub_and_muse_transport(
        config: &GatewayModelConfig,
        hub: Arc<LlmGatewayHub>,
        muse_transport: Arc<dyn MuseVmTransport>,
    ) -> Result<Self, LlmError> {
        let context = ProviderBuildContext::from_hub(&hub);
        let mut provider = Self::new(
            config,
            hub.leases(),
            ADAPTER_NAME,
            Some(muse_transport),
            Arc::clone(&context.persist_muse_runtime_credential),
        )?;
        provider.hub = Some(hub);
        Ok(provider)
    }
}
