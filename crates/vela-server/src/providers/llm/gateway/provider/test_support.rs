use std::sync::Arc;

use crate::{
    providers::{factory::ProviderBuildContext, llm::LlmError},
    services::llm_gateway::LlmGatewayHub,
};

use super::super::muse::client::MuseVmTransport;
use super::{ADAPTER_NAME, GatewayHttpProvider, GatewayProvider, LlmGatewayConfig, MuseProvider};

impl GatewayHttpProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let context = ProviderBuildContext::from_hub(&hub);
        let provider = super::build_provider(config, &context, ADAPTER_NAME)?;
        match provider {
            super::GatewayProvider::Http(provider) => Ok(provider),
            super::GatewayProvider::Muse(_) | super::GatewayProvider::LateBound(_) => {
                Err(LlmError::Rejected)
            }
        }
    }
}

impl MuseProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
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
        config: &LlmGatewayConfig,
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

impl GatewayProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let context = ProviderBuildContext::from_hub(&hub);
        let mut provider = super::build_provider(config, &context, ADAPTER_NAME)?;
        match &mut provider {
            Self::Muse(provider) => provider.hub = Some(hub),
            Self::LateBound(_) | Self::Http(_) => {}
        }
        Ok(provider)
    }

    pub(crate) fn with_hub_and_muse_transport(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
        muse_transport: Arc<dyn MuseVmTransport>,
    ) -> Result<Self, LlmError> {
        let context = ProviderBuildContext::from_hub(&hub);
        let mut provider = super::build_provider(config, &context, ADAPTER_NAME)?;
        match &mut provider {
            Self::Muse(provider) => provider.muse_transport = Some(muse_transport),
            Self::LateBound(provider) => provider.set_muse_transport_for_test(muse_transport),
            Self::Http(_) => return Err(LlmError::Rejected),
        }
        Ok(provider)
    }
}
