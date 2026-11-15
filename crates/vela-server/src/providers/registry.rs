use serde_json::{Map, Value};

use crate::database::provider_config::ProviderConfigError;

use super::{
    LocalRuntimeAdapter,
    assets::ProviderAssetManager,
    descriptor::{ProviderDescriptor, ProviderType},
    error::ProviderLoadError,
    factory::{AsrFactory, LlmFactory, TtsFactory, VadFactory},
    inspector::{BootstrapCapabilityInspector, DiscoveredCapabilities, ProviderInspectError},
    tts::TtsAdapterRules,
};

#[derive(Clone, Copy)]
pub enum AdapterFactory {
    Vad(&'static dyn VadFactory),
    Asr(&'static dyn AsrFactory),
    Llm(&'static dyn LlmFactory),
    Tts(&'static dyn TtsFactory),
}

#[derive(Clone, Copy)]
pub struct ProviderAdapterRegistration {
    pub descriptor: &'static ProviderDescriptor,
    pub bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
    /// Factory linked into this compile-time registration.
    pub factory: AdapterFactory,
    /// Whether the adapter accepts a persisted or environment-backed credential.
    pub supports_credential: bool,
    /// Present only for adapters that load model files from this host and plan native state.
    pub local: Option<LocalAdapterRegistration>,
    /// Canonicalizes one adapter's desired configuration after common shape and secret checks.
    pub validate_config: fn(&Value) -> Result<String, ProviderConfigError>,
    /// Applies deployment-owned values to internal runtime configuration.
    pub deployment_config: Option<fn(&mut Map<String, Value>, &crate::config::RuntimeConfig)>,
    /// Rules for binding and describing a TTS adapter.
    pub tts: Option<&'static dyn TtsAdapterRules>,
}

/// Model assets, native planning and local execution defaults owned by one adapter.
#[derive(Clone, Copy)]
pub struct LocalAdapterRegistration {
    pub assets: &'static dyn ProviderAssetManager,
    pub planner: &'static dyn LocalRuntimeAdapter,
    pub model_identity: &'static str,
    pub default_threads: i32,
    /// Whether an explicit model selection is retained when materializing effective config.
    pub preserve_model_selection: bool,
    /// Extra deployment executables that contribute to the physical resource identity.
    pub extra_executables: Option<fn(&crate::config::RuntimeConfig) -> Vec<std::path::PathBuf>>,
}

impl LocalAdapterRegistration {
    pub const fn new(
        assets: &'static dyn ProviderAssetManager,
        planner: &'static dyn LocalRuntimeAdapter,
        model_identity: &'static str,
        default_threads: i32,
    ) -> Self {
        Self {
            assets,
            planner,
            model_identity,
            default_threads,
            preserve_model_selection: false,
            extra_executables: None,
        }
    }

    pub const fn preserving_model_selection(mut self) -> Self {
        self.preserve_model_selection = true;
        self
    }

    pub const fn with_extra_executables(
        mut self,
        executables: fn(&crate::config::RuntimeConfig) -> Vec<std::path::PathBuf>,
    ) -> Self {
        self.extra_executables = Some(executables);
        self
    }
}

fn reject_config(_: &Value) -> Result<String, ProviderConfigError> {
    Err(ProviderConfigError::Invalid)
}

impl ProviderAdapterRegistration {
    pub const fn local(
        descriptor: &'static ProviderDescriptor,
        bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
        local: LocalAdapterRegistration,
        factory: AdapterFactory,
    ) -> Self {
        Self::remote(descriptor, bootstrap_inspector, factory).with_local(local)
    }

    pub const fn remote(
        descriptor: &'static ProviderDescriptor,
        bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
        factory: AdapterFactory,
    ) -> Self {
        Self {
            descriptor,
            bootstrap_inspector,
            factory,
            supports_credential: false,
            local: None,
            validate_config: reject_config,
            deployment_config: None,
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

    pub const fn with_deployment_config(
        mut self,
        apply: fn(&mut Map<String, Value>, &crate::config::RuntimeConfig),
    ) -> Self {
        self.deployment_config = Some(apply);
        self
    }

    pub const fn with_local(mut self, local: LocalAdapterRegistration) -> Self {
        self.local = Some(local);
        self
    }

    /// Attaches the selection and capability rules owned by a TTS adapter.
    pub const fn with_tts(mut self, rules: &'static dyn TtsAdapterRules) -> Self {
        self.tts = Some(rules);
        self
    }
}

pub struct ProviderAdapterRegistry {
    registrations: &'static [ProviderAdapterRegistration],
}

impl ProviderAdapterRegistry {
    pub fn admin_adapters(&self) -> impl Iterator<Item = (ProviderType, &'static str)> + '_ {
        self.list(None)
            .map(|descriptor| (descriptor.provider_type, descriptor.adapter))
    }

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

    /// Local model preparation and native planning declared by an adapter.
    pub fn local(&self, adapter: &str) -> Option<&'static LocalAdapterRegistration> {
        self.registration(adapter)
            .and_then(|item| item.local.as_ref())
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

    pub fn vad_factory(&self, adapter: &str) -> Result<&'static dyn VadFactory, ProviderLoadError> {
        self.factory(adapter, "VAD", |factory| match factory {
            AdapterFactory::Vad(factory) => Some(*factory),
            _ => None,
        })
    }

    pub fn asr_factory(&self, adapter: &str) -> Result<&'static dyn AsrFactory, ProviderLoadError> {
        self.factory(adapter, "ASR", |factory| match factory {
            AdapterFactory::Asr(factory) => Some(*factory),
            _ => None,
        })
    }

    pub fn llm_factory(&self, adapter: &str) -> Result<&'static dyn LlmFactory, ProviderLoadError> {
        self.factory(adapter, "LLM", |factory| match factory {
            AdapterFactory::Llm(factory) => Some(*factory),
            _ => None,
        })
    }

    pub fn tts_factory(&self, adapter: &str) -> Result<&'static dyn TtsFactory, ProviderLoadError> {
        self.factory(adapter, "TTS", |factory| match factory {
            AdapterFactory::Tts(factory) => Some(*factory),
            _ => None,
        })
    }

    fn factory<T: ?Sized>(
        &self,
        adapter: &str,
        kind: &'static str,
        select: impl FnOnce(&AdapterFactory) -> Option<&'static T>,
    ) -> Result<&'static T, ProviderLoadError> {
        self.registration(adapter)
            .and_then(|registration| select(&registration.factory))
            .ok_or_else(|| ProviderLoadError::UnsupportedAdapter {
                kind,
                adapter: adapter.into(),
            })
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
    super::tts::qualification_tts::REGISTRATION,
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
