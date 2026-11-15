//! Provider factory contracts shared by adapter-owned factory implementations.

use std::sync::Arc;

use crate::{
    config::{
        AsrInstanceConfig, LlmInstanceConfig, RuntimeConfig, TtsInstanceConfig, VadInstanceConfig,
    },
    providers::{AsrProvider, LlmProvider, ProviderLoadError, TtsProvider, VadProvider},
};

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
    fn build(&self, config: &LlmInstanceConfig) -> Result<Arc<dyn LlmProvider>, ProviderLoadError>;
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
