use super::{ResourceKey, RuntimeError};
use crate::workers::ProviderRuntimeAdmission;
use crate::{
    database::{DesiredProvider, secrets::SecretResolver},
    providers::RuntimeCatalog,
};
use std::{sync::Arc, time::Duration};

/// Wall-clock cost of each materialization stage, captured by the builder that retained the
/// resource. Values carry no provider identity, revision or resource hash, so they stay safe as
/// fixed-cardinality metrics and structured log fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaterializationTimings {
    pub artifact_prepare: Duration,
    pub provider_contract: Duration,
}

/// Estimate for adapters without local model files.
pub const REMOTE_DEFAULT_BYTES: u64 = 64 * 1024 * 1024;

/// What a materializer knows about a provider's resident memory before building it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryProfile {
    /// Override from deployment config. Wins over every other source.
    pub configured_bytes: Option<u64>,
    /// Hex SHA-256 identifying what would be built. `None` for adapters that are not measured.
    pub fingerprint: Option<String>,
    /// Estimate used when there is neither an override nor a learned value.
    pub default_bytes: u64,
}

impl MemoryProfile {
    /// A profile whose estimate is fixed by configuration, as test materializers declare it.
    pub fn configured(bytes: u64) -> Self {
        Self {
            configured_bytes: Some(bytes),
            fingerprint: None,
            default_bytes: bytes,
        }
    }

    /// The estimate admission uses today: the config override, else the default.
    pub fn estimate_bytes(&self) -> u64 {
        self.configured_bytes.unwrap_or(self.default_bytes)
    }
}

/// What a materializer would build for one snapshot, derived from metadata alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePlan {
    /// Explicit opt-in to share a backing pool. None conservatively isolates versions.
    pub resource_key: Option<ResourceKey>,
    pub memory: MemoryProfile,
    pub logical_capacity: usize,
    /// Backing native topology owned by one materialization. It equals the logical capacity for
    /// adapters that hold no resident per-worker native state; adapters with fixed replica topology
    /// set it so application concurrency cannot multiply native resources.
    pub physical_capacity: usize,
    /// Width shared by every provider of the same kind.
    pub global_capacity: Option<usize>,
}

impl RuntimePlan {
    /// A runtime no other version shares, as wide as its logical capacity.
    pub fn isolated(memory: MemoryProfile, capacity: usize) -> Self {
        Self {
            resource_key: None,
            memory,
            logical_capacity: capacity,
            physical_capacity: capacity,
            global_capacity: None,
        }
    }
}

/// What preparation established before `build` runs.
///
/// Preparation ensures the provider's files exist; `build` then resolves their paths and constructs
/// the runtime. Carrying the outcome forward keeps `build` from re-entering the asset layer, so a
/// materialization never downloads twice.
#[derive(Clone, Copy, Debug)]
pub enum PreparedRuntime {
    /// A remote adapter has no local model files to prepare.
    Remote,
    /// The provider's model files were present before the runtime was built.
    Local {
        /// Wall time spent ensuring assets, so a materialization can report which phase dominated.
        ensure: Duration,
    },
}

/// Blocking/native factory seam. The manager bounds execution and reserves before build.
/// A normal error means partial allocations have already acknowledged cleanup; uncertainty
/// must be reported as Quarantined so the memory reservation stays accounted and the version is
/// refused. Loader capacity returns once `build` itself has returned.
pub trait RuntimeMaterializer: Send + Sync {
    /// Everything admission needs to know before building. Metadata only: no native work, no
    /// credential resolution.
    fn plan(&self, snapshot: &DesiredProvider) -> Result<RuntimePlan, RuntimeError>;
    /// Optional artifact preparation runs inside the same bounded, accounted speculative build.
    /// Whatever it resolves is handed to `build`, so preparation is never repeated there. `None`
    /// means preparation did not run for this build.
    fn prepare_artifacts(
        &self,
        _: &DesiredProvider,
    ) -> Result<Option<PreparedRuntime>, RuntimeError> {
        Ok(None)
    }
    /// `prepared` carries whatever `prepare_artifacts` already resolved. A build that receives
    /// `None` must resolve the model itself, but may still reuse an already-trusted process result.
    ///
    /// `draft_secrets` is set only for an unsaved draft: its credentials belong to that request and
    /// replace the materializer's own resolver.
    fn build(
        &self,
        snapshot: &DesiredProvider,
        prepared: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        draft_secrets: Option<&dyn SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError>;
}

/// Resident backing resource. Unload returns true only after worker/thread/subprocess exit.
/// A resource with outstanding native work must keep returning false and remain quarantined.
pub trait RuntimeResource: Send + Sync {
    /// Safe metadata captured from the exact materialized adapter. No native execution.
    /// Actual installed-artifact identity captured by the builder, when available.
    fn resource_key(&self) -> Option<super::ResourceKey> {
        None
    }
    /// Cached capacity counters only; queried once at completion, never during GET.
    fn physical_admission(&self) -> Option<ProviderRuntimeAdmission> {
        None
    }
    /// Stage timings for the materialization that produced this resource. Adapters that build no
    /// native state report zeroed timings.
    fn materialization_timings(&self) -> MaterializationTimings {
        MaterializationTimings::default()
    }
    fn readiness(&self) -> crate::workers::NativeReadiness {
        Default::default()
    }
    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        Vec::new()
    }
    fn capabilities(&self) -> Option<serde_json::Value> {
        None
    }
    /// Whether `unload` could be acknowledged now. It must not close or change the resource: an
    /// idle drain skips a resource that is not ready rather than failing its unload, which would
    /// quarantine it.
    fn unload_ready(&self) -> bool {
        true
    }
    fn unload(&self) -> bool;
    fn runtimes_for(
        &self,
        _: &DesiredProvider,
        _: ProviderRuntimeAdmission,
    ) -> Option<RuntimeCatalog> {
        self.runtimes()
    }
    fn runtimes(&self) -> Option<RuntimeCatalog> {
        None
    }
}
