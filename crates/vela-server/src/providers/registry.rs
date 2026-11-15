use serde_json::Value;

use crate::database::provider_config::ProviderConfigError;

use super::{
    assets::ProviderAssetManager,
    descriptor::{ProviderDescriptor, ProviderType},
    inspector::{BootstrapCapabilityInspector, DiscoveredCapabilities, ProviderInspectError},
    tts::TtsAdapterRules,
};

#[derive(Clone, Copy)]
pub struct ProviderAdapterRegistration {
    pub descriptor: &'static ProviderDescriptor,
    pub bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
    /// Whether the adapter accepts a persisted or environment-backed credential.
    pub supports_credential: bool,
    /// Present only for adapters that load model files from this host. Remote adapters leave it
    /// `None`, which is how the runtime manager knows a provider has nothing to prepare.
    pub assets: Option<&'static dyn ProviderAssetManager>,
    /// Canonicalizes one adapter's desired configuration after common shape and secret checks.
    pub validate_config: fn(&Value) -> Result<String, ProviderConfigError>,
    /// Rules for binding and describing a TTS adapter.
    pub tts: Option<&'static dyn TtsAdapterRules>,
}

fn reject_config(_: &Value) -> Result<String, ProviderConfigError> {
    Err(ProviderConfigError::Invalid)
}

impl ProviderAdapterRegistration {
    pub const fn local(
        descriptor: &'static ProviderDescriptor,
        bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
        assets: Option<&'static dyn ProviderAssetManager>,
    ) -> Self {
        Self {
            descriptor,
            bootstrap_inspector,
            supports_credential: false,
            assets,
            validate_config: reject_config,
            tts: None,
        }
    }

    /// Marks an adapter as accepting a persisted or environment-backed credential.
    pub const fn with_credential(mut self) -> Self {
        self.supports_credential = true;
        self
    }

    pub const fn with_config_validator(
        mut self,
        validate_config: fn(&Value) -> Result<String, ProviderConfigError>,
    ) -> Self {
        self.validate_config = validate_config;
        self
    }

    /// Attaches the selection and capability rules owned by a TTS adapter.
    pub const fn with_tts(mut self, rules: &'static dyn TtsAdapterRules) -> Self {
        self.tts = Some(rules);
        self
    }

    pub const fn remote(
        descriptor: &'static ProviderDescriptor,
        bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
    ) -> Self {
        Self::local(descriptor, bootstrap_inspector, None)
    }
}

pub struct ProviderAdapterRegistry {
    registrations: &'static [ProviderAdapterRegistration],
}

impl ProviderAdapterRegistry {
    pub fn list(
        &self,
        provider_type: Option<ProviderType>,
    ) -> impl Iterator<Item = &'static ProviderDescriptor> {
        self.registrations
            .iter()
            .map(|item| item.descriptor)
            .filter(move |descriptor| {
                provider_type.is_none_or(|kind| descriptor.provider_type == kind)
            })
    }

    pub fn get(&self, adapter: &str) -> Option<&'static ProviderDescriptor> {
        self.registration(adapter)
            .map(|registration| registration.descriptor)
    }

    /// The full registration for an adapter, including how it obtains its model files.
    pub fn registration(&self, adapter: &str) -> Option<&'static ProviderAdapterRegistration> {
        self.registrations
            .iter()
            .find(|item| item.descriptor.adapter == adapter)
    }

    /// The asset manager an adapter registered, if it loads local model files.
    pub fn assets(&self, adapter: &str) -> Option<&'static dyn ProviderAssetManager> {
        self.registration(adapter).and_then(|item| item.assets)
    }

    pub fn validate_config(
        &self,
        adapter: &str,
        value: &Value,
    ) -> Result<String, ProviderConfigError> {
        self.registration(adapter)
            .map(|registration| (registration.validate_config)(value))
            .unwrap_or(Err(ProviderConfigError::Invalid))
    }

    /// TTS binding and capability rules declared by an adapter.
    pub fn tts(&self, adapter: &str) -> Option<&'static dyn TtsAdapterRules> {
        self.registration(adapter).and_then(|item| item.tts)
    }

    pub fn supports(&self, adapter: &str, provider_type: &str) -> bool {
        self.get(adapter)
            .is_some_and(|descriptor| descriptor.provider_type.as_str() == provider_type)
    }

    pub fn discover(
        &self,
        adapter: &str,
        selection: &Value,
    ) -> Result<DiscoveredCapabilities, ProviderInspectError> {
        self.registration(adapter)
            .and_then(|item| item.bootstrap_inspector)
            .ok_or(ProviderInspectError::Unsupported)?
            .inspect(selection)
    }
}

static REGISTRATIONS: &[ProviderAdapterRegistration] = &[
    #[cfg(feature = "qualification-providers")]
    super::vad::qualification::REGISTRATION,
    #[cfg(feature = "qualification-providers")]
    super::asr::qualification::REGISTRATION,
    #[cfg(feature = "qualification-providers")]
    super::llm::qualification::REGISTRATION,
    #[cfg(feature = "qualification-providers")]
    super::tts::qualification::REGISTRATION,
    super::vad::silero::descriptor::REGISTRATION,
    super::asr::zipformer::descriptor::REGISTRATION,
    super::asr::gipformer::descriptor::REGISTRATION,
    super::asr::sensevoice::descriptor::REGISTRATION,
    super::llm::openai::descriptor::REGISTRATION,
    super::llm::opencode_free::REGISTRATION,
    super::llm::gateway::descriptor::REGISTRATION,
    super::tts::zerotts::descriptor::REGISTRATION,
    super::tts::chillaudio::descriptor::REGISTRATION,
    super::tts::edge_tts::descriptor::REGISTRATION,
    super::tts::vieneu::descriptor::REGISTRATION,
    super::tts::kokoro_vi::descriptor::REGISTRATION,
    super::tts::kokoro_vi_lite::descriptor::REGISTRATION,
    super::tts::vifasttts::descriptor::REGISTRATION,
];

pub fn compiled_provider_adapter_registry() -> &'static ProviderAdapterRegistry {
    static REGISTRY: ProviderAdapterRegistry = ProviderAdapterRegistry {
        registrations: REGISTRATIONS,
    };
    &REGISTRY
}
