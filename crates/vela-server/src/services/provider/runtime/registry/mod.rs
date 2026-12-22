use super::{
    ProviderVersion, ResourceKey, ResourceLease, RuntimeAccounting, RuntimeError, RuntimeLimits,
    RuntimeMaterializer, RuntimePlan, RuntimeResource, RuntimeState, lease::LeaseLifetime,
};
use crate::{
    database::DesiredProvider,
    lifecycle::AdmissionGate,
    session::pilot::{PilotAdmission, PilotPermit},
    workers::ProviderRuntimeAdmission,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, watch},
    time::{Instant, timeout_at},
};
use tokio_util::sync::CancellationToken;

mod acquire;
mod admit;
mod build;
mod complete;
mod construct;
mod drain;
mod inspect;
mod placement;
mod state;

pub(super) use drain::DrainScope;
use placement::{Demand, Placement};
pub(super) use state::ResourceId;
use state::*;

pub struct ProviderRuntimeManager {
    metrics: Arc<super::RuntimeMetrics>,
    limits: RuntimeLimits,
    budget_bytes: u64,
    pub(super) probe: Arc<dyn super::MemoryProbe>,
    store: Arc<dyn super::EstimateStore>,
    /// Learned peak per fingerprint, loaded once from the store and only ever raised.
    learned: Mutex<HashMap<String, u64>>,
    /// Fingerprints whose learned value was clamped to the budget, so the warning is logged once.
    clamp_warned: Mutex<std::collections::HashSet<String>>,
    pub(super) probe_warnings: super::memory::ProbeWarnings,
    builder: Arc<dyn RuntimeMaterializer>,
    gate: Arc<AdmissionGate>,
    stopping: CancellationToken,
    loads: Arc<Semaphore>,
    attempts: Arc<Semaphore>,
    waiters: Arc<Semaphore>,
    registry: Mutex<Registry>,
    // Cold materialization admits against active voice/enrollment work through this
    // deployment-wide envelope. A disabled envelope admits everything.
    pilot: PilotAdmission,
}
impl std::fmt::Debug for ProviderRuntimeManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRuntimeManager")
            .finish_non_exhaustive()
    }
}

pub(super) struct IdleDrain {
    pub id: ResourceId,
    pub native: Arc<dyn RuntimeResource>,
}
