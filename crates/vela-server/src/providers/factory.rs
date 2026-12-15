//! Provider factory contracts shared by adapter-owned factory implementations.

use std::sync::{Arc, Weak};

use futures_util::future::BoxFuture;

use crate::{
    config::{
        AsrInstanceConfig, LlmInstanceConfig, RuntimeConfig, TtsInstanceConfig, VadInstanceConfig,
    },
    providers::{AsrProvider, LlmProvider, ProviderLoadError, TtsProvider, VadProvider},
    services::llm_gateway::{GatewayLeases, LlmGatewayHub},
};

pub(crate) type PersistMuseRuntimeCredential = Arc<
    dyn Fn(
            String,
            crate::services::llm_gateway::vendors::muse::config::MuseAccountCredential,
            Option<String>,
        ) -> BoxFuture<'static, ()>
        + Send
        + Sync,
>;

/// Runtime dependencies needed when an adapter builds an LLM provider.
///
/// Gateway leases are created before startup materializes providers, so an OAuth-backed provider
/// always captures the same data plane that the application will reload from its database.
#[derive(Clone)]
pub struct ProviderBuildContext {
    pub gateway: Arc<GatewayLeases>,
    pub(crate) persist_muse_runtime_credential: PersistMuseRuntimeCredential,
}

impl ProviderBuildContext {
    pub(crate) fn from_hub(hub: &Arc<LlmGatewayHub>) -> Self {
        let weak_hub: Weak<LlmGatewayHub> = Arc::downgrade(hub);
        Self {
            gateway: hub.leases(),
            persist_muse_runtime_credential: Arc::new(move |account_key, credential, email| {
                let hub = weak_hub.clone();
                Box::pin(async move {
                    if let Some(hub) = hub.upgrade() {
                        hub.persist_muse_runtime_credential(&account_key, credential, email)
                            .await;
                    }
                })
            }),
        }
    }

    pub(crate) fn with_gateway(gateway: Arc<GatewayLeases>) -> Self {
        Self {
            gateway,
            persist_muse_runtime_credential: Arc::new(|_, _, _| Box::pin(async {})),
        }
    }

    /// A context whose hub holds no gateway accounts. Tools and tests that run no gateway calls
    /// pass it explicitly; runtime paths receive the application's own context instead.
    pub fn isolated() -> Self {
        let hub = Arc::new(LlmGatewayHub::new(
            None,
            Arc::new(crate::database::secrets::EnvSecretResolver),
        ));
        Self::with_gateway(hub.leases())
    }
}

pub trait VadFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    /// Resolves adapter-owned logical segmentation settings from a desired provider snapshot.
    fn logical_timing(
        &self,
        _config_json: &str,
    ) -> Option<(crate::audio::VadSegmenterConfig, u64)> {
        None
    }
    fn model_identity<'a>(
        &self,
        config: &'a VadInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError>;
    /// Resolves this adapter's model files and builds the runtime. It never downloads files.
    fn build(
        &self,
        config: &VadInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn VadProvider>, ProviderLoadError>;
}

pub trait AsrFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn model_identity<'a>(
        &self,
        config: &'a AsrInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError>;
    fn build(
        &self,
        config: &AsrInstanceConfig,
        runtime: &RuntimeConfig,
        max_buffered_samples: usize,
    ) -> Result<Arc<dyn AsrProvider>, ProviderLoadError>;
}

pub trait LlmFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn build(
        &self,
        config: &LlmInstanceConfig,
        context: &ProviderBuildContext,
    ) -> Result<Arc<dyn LlmProvider>, ProviderLoadError>;
}

pub trait TtsFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn model_identity<'a>(
        &self,
        config: &'a TtsInstanceConfig,
    ) -> Result<Option<&'a str>, ProviderLoadError>;
    fn build(
        &self,
        config: &TtsInstanceConfig,
        runtime: &RuntimeConfig,
    ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError>;
}
