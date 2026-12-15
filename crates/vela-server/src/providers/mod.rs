//! Local inference seams and adapters. Provider code never owns workers or Voice Sessions.

pub mod assets;
pub mod capabilities;
pub mod capacity;
mod catalog;
pub(crate) mod chillaudio_task;
pub(crate) mod config_catalog;
pub(crate) mod gateway_llm;
pub(crate) mod gateway_model;
pub(crate) mod gateway_model_config;
mod database_loader;
mod descriptor;
mod error;
mod factory;
mod factory_support;
pub(crate) mod health_probes;
pub mod inspector;
mod loader;
mod local_runtime;
pub mod registry;
mod runtime_catalog;
mod set;
#[cfg(test)]
pub(crate) mod test_hub;
#[cfg(test)]
pub(crate) mod test_support;

pub mod asr;
pub mod llm;
pub mod speaker;
pub mod tts;
pub mod vad;

pub use asr::{AsrEvent, AsrProvider, AsrResult, AsrSession, AsrTimedSegment};
pub use assets::{Asset, AssetError, VoiceAsset};
pub use catalog::{ProviderCatalog, ProviderLookupError};
pub use database_loader::{
    DatabaseMaterialization, DatabaseRuntimeFailure, DatabaseRuntimeSnapshot, DatabaseRuntimeState,
    DatabaseRuntimeStatus, RequiredProviderUnavailable, materialize_database_providers,
    materialize_provider, materialize_provider_with_admission,
};
pub(crate) use database_loader::{
    materialize_database_providers_with_context_and_metering, materialize_gateway_entries,
};
pub use descriptor::{AdapterSummary, ProviderDescriptor, ProviderType};
pub use inspector::{DiscoveredCapabilities, ProviderInspectError};
pub use registry::{
    AdapterFactory, LocalAdapterRegistration, ProviderAdapterRegistry,
    compiled_provider_adapter_registry,
};

pub fn admin_provider_adapter_matches_kind(kind: &str, adapter: &str) -> bool {
    compiled_provider_adapter_registry().supports(adapter, kind)
}
pub use error::{AsrError, ProviderLoadError, VadError};
pub use factory::{AsrFactory, LlmFactory, ProviderBuildContext, TtsFactory, VadFactory};
pub use llm::{
    DurableMediaProvider, LlmCapabilityTag, LlmError, LlmEvent, LlmOperation, LlmOutput,
    LlmProvider, MAX_REFERENCE_IMAGES, MediaPart, OperationJournal, OperationState, ReferenceImage,
};
pub(crate) use loader::{LoadedProviders, load_local_with_metering, vad_timing};

pub use factory_support::local_model_identity;
pub use local_runtime::{LocalRuntimeAdapter, configured_physical_replicas};
pub(crate) use local_runtime::{
    local_asset_manager, local_default_peak_bytes_per_replica, local_default_thread_map,
    local_default_threads, local_runtime_adapter, local_uses_onnx_runtime,
};
pub use runtime_catalog::{
    DiagnosticRuntimeError, DiagnosticRuntimeKind, LoadedVad, ResolvedAgentRuntimes,
    RuntimeCatalog, RuntimeResolveError, TtsDiagnosticValidationError,
};
pub use set::ProviderSet;
pub use tts::{
    TtsDiagnosticRequest, TtsError, TtsProvider, TtsSelection, TtsSynthesisRequest, TtsWorker,
};
pub use vad::{VadInput, VadProbability, VadProvider, VadSession};

mod deployment_snapshot;
pub use deployment_snapshot::deployment_provider_snapshot;

pub(crate) use database_loader::{
    ProviderMaterializationContext, ProviderSource, materialize_provider_from_artifacts,
};

pub(crate) use factory_support::effective_local_config;
