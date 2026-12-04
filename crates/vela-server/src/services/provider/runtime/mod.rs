//! Application-owned exact-version acquisition. No database access or Voice Session state.
mod budget;
mod estimates;
mod factory;
mod identity;
mod lease;
mod lifecycle;
mod materialize;
mod memory;
mod plan;
mod registry;
mod status;

pub use budget::RuntimeLimits;
pub use estimates::{EstimateStore, MemoryEstimateStore, StoreError};
pub use factory::{FactoryDiagnostics, FactoryMaterializer};
pub use identity::{ProviderIdentity, ProviderVersion, ResourceKey};
pub use lease::ResourceLease;
pub use materialize::{
    MaterializationTimings, MemoryProfile, PreparedRuntime, REMOTE_DEFAULT_BYTES,
    RuntimeMaterializer, RuntimeResource,
};
pub use memory::{
    BUDGET_FRACTION, FALLBACK_BUDGET_BYTES, FixedMemoryProbe, MemoryProbe, OsMemoryProbe, PRESSURE_CHECK_INTERVAL, PRESSURE_FLOOR_BYTES,
};
pub use plan::{LocalExecutionRequirements, LocalRuntimePlan, PhysicalCapacity};
pub use registry::ProviderRuntimeManager;
pub use status::{RuntimeAccounting, RuntimeError, RuntimeInspection, RuntimeState};

mod metrics;
pub use metrics::{
    RuntimeCounter, RuntimeMetrics, RuntimePhase, RuntimeTimer, VoiceAdmissionEvent,
    VoiceAdmissionOutcome, VoiceAdmissionWorkload,
};
