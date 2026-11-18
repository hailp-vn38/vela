use std::sync::Arc;

use crate::{providers::llm::LlmError, services::llm_gateway::LlmGatewayHub};

use super::super::muse::client::MuseVmTransport;
use super::{
    ADAPTER_NAME, GatewayHttpProvider, GatewayProvider, LlmGatewayConfig, MuseProvider,
};

impl GatewayHttpProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let leases = hub.leases();
        let vendor = leases
            .vendor_of(&config.gateway_binding)
            .filter(|vendor| *vendor != crate::services::llm_gateway::GatewayVendor::Muse)
            .ok_or(LlmError::Rejected)?;
        Self::with_leases_and_adapter(config, leases, ADAPTER_NAME, vendor)
    }
}

impl MuseProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let mut provider = Self::new(config, hub.leases(), ADAPTER_NAME, None)?;
        provider.hub = Some(hub);
        Ok(provider)
    }

    pub(crate) fn with_hub_and_muse_transport(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
        muse_transport: Arc<dyn MuseVmTransport>,
    ) -> Result<Self, LlmError> {
        let mut provider = Self::new(config, hub.leases(), ADAPTER_NAME, Some(muse_transport))?;
        provider.hub = Some(hub);
        Ok(provider)
    }
}

impl GatewayProvider {
    pub(crate) fn with_hub(
        config: &LlmGatewayConfig,
        hub: Arc<LlmGatewayHub>,
    ) -> Result<Self, LlmError> {
        let leases = hub.leases();
        let mut provider = super::build_provider(config, leases, ADAPTER_NAME)?;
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
        let mut provider = Self::with_hub(config, hub)?;
        match &mut provider {
            Self::Muse(provider) => provider.muse_transport = Some(muse_transport),
            Self::LateBound(provider) => provider.set_muse_transport_for_test(muse_transport),
            Self::Http(_) => return Err(LlmError::Rejected),
        }
        Ok(provider)
    }
}
