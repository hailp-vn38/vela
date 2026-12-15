use super::{
    ProviderVersion, ResourceLease, RuntimeAccounting, RuntimeError, RuntimeLimits,
    RuntimeMaterializer, RuntimeResource, RuntimeState, lease::LeaseLifetime,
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

/// Quarantine is sticky for the process lifetime and refuses every later admission of the
/// version, so each transition is logged once with the provider and why; without it the operator
/// sees only `provider_runtime_quarantined` at the session boundary.
fn log_quarantine(version: &ProviderVersion, cause: &'static str) {
    tracing::warn!(
        subsystem = "provider.runtime",
        event = "provider_runtime_quarantined",
        provider = ?version.identity,
        revision = version.revision,
        cause,
        "provider runtime quarantined until process restart"
    );
}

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
    // deployment-wide envelope. Unset (tests, pilot disabled) means no gating.
    pilot: std::sync::OnceLock<PilotAdmission>,
}
impl std::fmt::Debug for ProviderRuntimeManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRuntimeManager")
            .finish_non_exhaustive()
    }
}
struct Registry {
    entries: HashMap<ProviderVersion, Entry>,
    evicted: std::collections::VecDeque<(Option<super::ResourceKey>, ProviderVersion)>,
    /// Deployment versions retained for the process lifetime. Kept apart from entries so a
    /// default that was drained after quarantine is retained again once it is rebuilt.
    retained_deployments: std::collections::HashSet<ProviderVersion>,
    next_generation: u64,
    reserved_bytes: u64,
    build_attempts: u64,
    // Capacities are process-wide configuration, so an identity or kind never changes width
    // across revisions; a mismatch is a configuration error rather than a resize.
    quotas: HashMap<super::ProviderIdentity, (usize, ProviderRuntimeAdmission)>,
    global_quotas: HashMap<String, (usize, ProviderRuntimeAdmission)>,
}
impl Registry {
    /// Quarantine a backing resource as one unit: its owner and every alias sharing it.
    fn quarantine(&mut self, owner: &ProviderVersion, cause: &'static str) {
        // A quarantined resource is drained again (and on shutdown, repeatedly); only the
        // transition is worth a log line.
        if self
            .entries
            .get(owner)
            .is_some_and(|entry| entry.state != RuntimeState::Quarantined)
        {
            log_quarantine(owner, cause);
        }
        for entry in self
            .entries
            .values_mut()
            .filter(|entry| entry.owner == *owner)
        {
            entry.state = RuntimeState::Quarantined;
            entry.error = Some(RuntimeError::Quarantined);
            entry.changed.send_replace(RuntimeState::Quarantined);
        }
    }
    /// Reservations held by quarantined builds that produced no resource. Nothing can unload
    /// them, so they stay accounted but no drain will ever return them. A resource whose unload
    /// failed or timed out still holds a resource and may yet acknowledge, so it is not counted.
    fn unreclaimable_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter(|(version, entry)| {
                **version == entry.owner
                    && entry.state == RuntimeState::Quarantined
                    && entry.resource.is_none()
            })
            .map(|(_, entry)| entry.bytes)
            .sum()
    }
}
struct Entry {
    owner: ProviderVersion,
    resource_key: Option<super::ResourceKey>,
    retained: bool,
    physical_admission: Option<ProviderRuntimeAdmission>,
    health_flags: Vec<Arc<std::sync::atomic::AtomicBool>>,
    capabilities: Option<serde_json::Value>,
    generation: u64,
    state: RuntimeState,
    changed: watch::Sender<RuntimeState>,
    resource: Option<Arc<dyn RuntimeResource>>,
    error: Option<RuntimeError>,
    bytes: u64,
    leases: usize,
    waiters: usize,
    idle_since: Instant,
    retry_at: Instant,
    unload_running: bool,
}
impl Entry {
    fn alias(&self) -> Self {
        let (changed, _) = watch::channel(self.state);
        Self {
            owner: self.owner.clone(),
            resource_key: self.resource_key.clone(),
            retained: false,
            physical_admission: self.physical_admission.clone(),
            health_flags: self.health_flags.clone(),
            capabilities: self.capabilities.clone(),
            generation: self.generation,
            state: self.state,
            changed,
            resource: self.resource.clone(),
            error: self.error,
            bytes: 0,
            leases: 0,
            waiters: 0,
            idle_since: Instant::now(),
            retry_at: self.retry_at,
            unload_running: self.unload_running,
        }
    }
    fn healthy(&self) -> bool {
        self.health_flags
            .iter()
            .all(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    }
}
struct Waiter {
    manager: Arc<ProviderRuntimeManager>,
    version: ProviderVersion,
    generation: u64,
    _capacity: OwnedSemaphorePermit,
}
impl Drop for Waiter {
    fn drop(&mut self) {
        let mut registry = self
            .manager
            .registry
            .lock()
            .expect("runtime registry poisoned");
        if let Some(entry) = registry.entries.get_mut(&self.version)
            && entry.generation == self.generation
        {
            entry.waiters -= 1;
        }
    }
}

impl ProviderRuntimeManager {
    /// A manager whose learned estimates live only in this process.
    pub fn new(
        limits: RuntimeLimits,
        builder: Arc<dyn RuntimeMaterializer>,
        gate: Arc<AdmissionGate>,
        probe: Arc<dyn super::MemoryProbe>,
    ) -> Result<Arc<Self>, RuntimeError> {
        Self::with_estimate_store(
            limits,
            builder,
            gate,
            probe,
            Arc::new(super::MemoryEstimateStore::default()),
        )
    }

    pub fn with_estimate_store(
        limits: RuntimeLimits,
        builder: Arc<dyn RuntimeMaterializer>,
        gate: Arc<AdmissionGate>,
        probe: Arc<dyn super::MemoryProbe>,
        store: Arc<dyn super::EstimateStore>,
    ) -> Result<Arc<Self>, RuntimeError> {
        limits.validate()?;
        if probe.limit_bytes().is_none() {
            tracing::warn!(
                "os memory unreadable; resident budget uses configured or fallback value"
            );
        }
        let budget_bytes = super::memory::resolve_budget(probe.as_ref(), limits.max_resident_bytes);
        let manager = Arc::new(Self {
            metrics: Arc::new(super::RuntimeMetrics::default()),
            loads: Arc::new(Semaphore::new(limits.max_parallel_loads)),
            attempts: Arc::new(Semaphore::new(
                limits.max_parallel_loads + limits.max_pending_loads,
            )),
            waiters: Arc::new(Semaphore::new(limits.max_waiters)),
            limits,
            budget_bytes,
            probe,
            learned: Mutex::new(store.load_all().into_iter().collect()),
            clamp_warned: Mutex::default(),
            probe_warnings: Default::default(),
            store,
            builder,
            gate,
            stopping: CancellationToken::new(),
            pilot: std::sync::OnceLock::new(),
            registry: Mutex::new(Registry {
                entries: HashMap::new(),
                evicted: Default::default(),
                retained_deployments: Default::default(),
                next_generation: 1,
                reserved_bytes: 0,
                build_attempts: 0,
                quotas: HashMap::new(),
                global_quotas: HashMap::new(),
            }),
        });
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let weak = Arc::downgrade(&manager);
            let stopping = manager.stopping.clone();
            let interval = Duration::from_millis(manager.limits.idle_ttl_ms.clamp(1000, 30_000));
            runtime.spawn(async move {
                loop {
                    tokio::select! { _ = stopping.cancelled() => break, _ = tokio::time::sleep(interval) => {} }
                    let Some(manager) = weak.upgrade() else { break };
                    let _ = manager.evict_expired().await;
                }
            });
            let weak = Arc::downgrade(&manager);
            let stopping = manager.stopping.clone();
            runtime.spawn(async move {
                loop {
                    tokio::select! { _ = stopping.cancelled() => break, _ = tokio::time::sleep(super::memory::PRESSURE_CHECK_INTERVAL) => {} }
                    let Some(manager) = weak.upgrade() else { break };
                    manager.relieve_memory_pressure().await;
                }
            });
        }
        Ok(manager)
    }

    /// Bytes admission reserves for a provider, and whether its fingerprint has nothing learned.
    ///
    /// The configured override wins, then the learned value (never above the budget, so it cannot
    /// make an adapter permanently unadmittable), then the default. Reads only memory.
    fn estimate(&self, profile: &super::MemoryProfile) -> (u64, bool) {
        let learned = profile.fingerprint.as_ref().and_then(|fingerprint| {
            let learned = *self
                .learned
                .lock()
                .expect("learned estimates poisoned")
                .get(fingerprint)?;
            if learned > self.budget_bytes
                && self
                    .clamp_warned
                    .lock()
                    .expect("clamp warnings poisoned")
                    .insert(fingerprint.clone())
            {
                tracing::warn!(
                    fingerprint = %fingerprint,
                    learned_bytes = learned,
                    budget_bytes = self.budget_bytes,
                    "learned estimate exceeds the resident budget; admission uses the budget"
                );
            }
            Some(learned.min(self.budget_bytes))
        });
        let unlearned = profile.fingerprint.is_some() && learned.is_none();
        let bytes = profile
            .configured_bytes
            .or(learned)
            .unwrap_or(profile.default_bytes);
        (bytes, unlearned)
    }

    /// Fold one build's RSS growth into the learned estimates. Runs after the runtime is Ready, so
    /// the reservation of the runtime just built is untouched. A store failure is only logged.
    fn learn(&self, snapshot: &DesiredProvider, measure: &Measure, growth: u64) {
        let measured = super::memory::measured_bytes(growth);
        if measured > measure.reserved {
            tracing::warn!(
                adapter = %snapshot.adapter,
                reserved_bytes = measure.reserved,
                measured_bytes = measured,
                "provider runtime used more memory than it reserved"
            );
            self.metrics
                .increment(super::RuntimeCounter::EstimateExceeded);
        }
        let learned = super::memory::learned_bytes(measured);
        self.learned
            .lock()
            .expect("learned estimates poisoned")
            .entry(measure.fingerprint.clone())
            .and_modify(|stored| *stored = (*stored).max(learned))
            .or_insert(learned);
        if self
            .store
            .record(&measure.fingerprint, &snapshot.adapter, learned)
            .is_err()
        {
            tracing::warn!(adapter = %snapshot.adapter, "learned estimate was not stored");
        }
    }

    /// Log each configured estimate that can never be admitted under this manager's budget.
    pub fn warn_overrides_above_budget<'a>(
        &self,
        overrides: impl IntoIterator<Item = (&'a String, &'a u64)>,
    ) {
        for (adapter, bytes) in overrides {
            if *bytes > self.budget_bytes {
                tracing::warn!(
                    adapter = %adapter,
                    bytes = *bytes,
                    budget = self.budget_bytes,
                    "configured estimate exceeds the resident budget"
                );
            }
        }
    }

    /// Attach the deployment-wide pilot envelope. Cold materialization then admits
    /// atomically against active voice/enrollment work: a build only starts while both
    /// are idle, and both stay busy until the attempt reaches its terminal state.
    pub fn set_pilot_admission(&self, pilot: PilotAdmission) {
        let _ = self.pilot.set(pilot);
    }

    pub async fn acquire(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
    ) -> Result<ResourceLease, RuntimeError> {
        let deadline = Instant::now() + Duration::from_millis(self.limits.admission_timeout_ms);
        self.acquire_until(snapshot, deadline).await
    }

    /// Caller stages share this overall deadline. The native attempt outlives cancelled waiters.
    pub async fn acquire_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id == 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion::database(snapshot.id, snapshot.revision);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    /// Acquires the runtime of a `llm_gateway_models` row. The snapshot is built from the row, and
    /// its revision is a fingerprint of the row's settings, so an edit gets a fresh runtime.
    pub async fn acquire_gateway_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id <= 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion::gateway(snapshot.key.clone(), snapshot.revision);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    pub async fn acquire_deployment_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id != 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = deployment_version(&snapshot);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    pub async fn acquire_draft_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        secrets: Arc<dyn crate::database::secrets::SecretResolver>,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        // Drafts carry the deployment-shaped identity (id 0, revision 1) until saved.
        if !valid_snapshot(&snapshot) || snapshot.id != 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion {
            identity: super::ProviderIdentity::Draft(uuid::Uuid::new_v4()),
            revision: 1,
        };
        let admission = Admission {
            draft_secrets: Some(secrets),
            ..Admission::explicit()
        };
        self.acquire_admitted(snapshot, version, deadline, admission)
            .await
    }

    /// One exact-version acquisition under a shared deadline. Memory pressure evicts one LRU
    /// idle resource per round; a version unloaded while this caller waited is admitted again
    /// instead of failing, since the eviction raced an acquisition it could not see.
    async fn acquire_admitted(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        deadline: Instant,
        mut admission: Admission,
    ) -> Result<ResourceLease, RuntimeError> {
        let mut last_error = RuntimeError::MemoryPressure;
        // Each pressure round evicts one of at most max_resources resources; the extra rounds
        // allow a re-admission after a drain. The shared deadline bounds every pass regardless.
        for _ in 0..=self.limits.max_resources + 1 {
            match self
                .acquire_version_until(
                    snapshot.clone(),
                    version.clone(),
                    deadline,
                    admission.preclaimed_load.take(),
                    admission.draft_secrets.clone(),
                )
                .await
            {
                Ok(Joined::Lease(lease)) => return Ok(lease),
                // Speculation owns no loader slot after its first pass and must never queue.
                Ok(Joined::OsMemoryShort) => return Err(RuntimeError::MemoryPressure),
                Ok(Joined::Readmit) if admission.speculative => return Err(RuntimeError::Busy),
                Ok(Joined::Readmit) => last_error = RuntimeError::Unavailable,
                Err(RuntimeError::MemoryPressure) if admission.evict_on_pressure => {
                    if self.evict_pressure_until(deadline).await? == 0 {
                        return Err(RuntimeError::MemoryPressure);
                    }
                    last_error = RuntimeError::MemoryPressure;
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error)
    }

    async fn acquire_version_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        deadline: Instant,
        preclaimed_load: Option<OwnedSemaphorePermit>,
        draft_secrets: Option<Arc<dyn crate::database::secrets::SecretResolver>>,
    ) -> Result<Joined, RuntimeError> {
        if Instant::now() >= deadline {
            return Err(RuntimeError::Timeout);
        }
        if !self.gate.is_open() || self.stopping.is_cancelled() {
            return Err(RuntimeError::ShuttingDown);
        }
        let capacity = self
            .waiters
            .clone()
            .try_acquire_owned()
            .map_err(|_| RuntimeError::Busy)?;
        // Estimation must be cheap and metadata-only; native work belongs exclusively in build.
        let _timer = self.metrics.timer(super::RuntimePhase::Acquisition);
        let resource_key = self.builder.resource_key(&snapshot)?;
        let profile = self.builder.memory_profile(&snapshot)?;
        let (bytes, unlearned) = self.estimate(&profile);
        if bytes == 0 {
            return Err(RuntimeError::Configuration);
        }
        let total = self.builder.logical_capacity(&snapshot)?;
        if !(1..=4096).contains(&total) {
            return Err(RuntimeError::Configuration);
        }
        // A shared physical pool is admitted at its own native width, not at application
        // concurrency, so extra logical views can never run concurrent work on one engine.
        let physical_total = if resource_key.is_some() {
            let physical_total = self.builder.physical_capacity(&snapshot)?;
            if !(1..=4096).contains(&physical_total) {
                return Err(RuntimeError::Configuration);
            }
            physical_total
        } else {
            total
        };
        let global_capacity = self.builder.global_capacity(&snapshot)?;
        if global_capacity.is_some_and(|value| !(1..=4096).contains(&value)) {
            return Err(RuntimeError::Configuration);
        }
        // Read before the registry lock: the probe may block on OS calls.
        let available = self.probe_warnings.available(self.probe.as_ref());
        let (changes, generation, start, quota, cold_permit) = {
            let mut registry = self.registry.lock().expect("runtime registry poisoned");
            let now = Instant::now();
            registry.entries.retain(|_, entry| {
                !(entry.state == RuntimeState::Failed
                    && entry.waiters == 0
                    && now >= entry.retry_at)
            });
            let identities: std::collections::HashSet<_> = registry
                .entries
                .keys()
                .map(|version| version.identity.clone())
                .collect();
            registry
                .quotas
                .retain(|identity, _| identities.contains(identity));
            if registry
                .quotas
                .get(&version.identity)
                .is_some_and(|(existing, _)| *existing != total)
            {
                return Err(RuntimeError::Configuration);
            }
            if let Some(capacity) = global_capacity
                && registry
                    .global_quotas
                    .get(&snapshot.kind)
                    .is_some_and(|(existing, _)| *existing != capacity)
            {
                return Err(RuntimeError::Configuration);
            }
            let mut cold_permit = None;
            let start = if !registry.entries.contains_key(&version) {
                if registry.entries.len() >= self.limits.max_version_entries {
                    let mut idle_aliases: Vec<_> = registry
                        .entries
                        .iter()
                        .filter(|(v, e)| {
                            **v != e.owner && !e.retained && e.leases == 0 && e.waiters == 0
                        })
                        .map(|(v, e)| (v.clone(), e.idle_since))
                        .collect();
                    idle_aliases.sort_by_key(|(_, idle)| *idle);
                    if let Some((alias, _)) = idle_aliases.first() {
                        registry.entries.remove(alias);
                    }
                    if registry.entries.len() >= self.limits.max_version_entries {
                        return Err(RuntimeError::Busy);
                    }
                }
                let shared = resource_key
                    .as_ref()
                    .and_then(|key| {
                        registry.entries.iter().find(|(v, e)| {
                            **v == e.owner
                                && e.bytes > 0
                                && matches!(
                                    e.state,
                                    RuntimeState::Queued
                                        | RuntimeState::Loading
                                        | RuntimeState::Ready
                                )
                                && e.healthy()
                                && e.resource_key.as_ref() == Some(key)
                        })
                    })
                    .map(|(_, entry)| entry.alias());
                if let Some(mut alias) = shared {
                    alias.retained = registry.retained_deployments.contains(&version);
                    registry.entries.insert(version.clone(), alias);
                    None
                } else {
                    let resources = registry
                        .entries
                        .values()
                        .filter(|entry| entry.bytes > 0)
                        .count();
                    if bytes > self.budget_bytes {
                        tracing::warn!(
                            adapter = %snapshot.adapter,
                            bytes,
                            budget = self.budget_bytes,
                            "provider estimate exceeds the resident budget"
                        );
                        return Err(RuntimeError::Configuration);
                    }
                    if resources >= self.limits.max_resources
                        || bytes > self.budget_bytes.saturating_sub(registry.reserved_bytes)
                    {
                        return Err(RuntimeError::MemoryPressure);
                    }
                    // Pending builds may already occupy part of `available`; counting them
                    // again is deliberately conservative.
                    let pending_build_bytes: u64 = registry
                        .entries
                        .iter()
                        .filter(|(v, e)| {
                            **v == e.owner
                                && matches!(e.state, RuntimeState::Queued | RuntimeState::Loading)
                        })
                        .map(|(_, e)| e.bytes)
                        .sum();
                    if available.is_some_and(|available| {
                        bytes
                            .saturating_add(super::memory::PRESSURE_FLOOR_BYTES)
                            .saturating_add(pending_build_bytes)
                            > available
                    }) {
                        return Ok(Joined::OsMemoryShort);
                    }
                    let attempt = self
                        .attempts
                        .clone()
                        .try_acquire_owned()
                        .map_err(|_| RuntimeError::Busy)?;
                    // Atomic cold admission: claim the pilot permit before the attempt
                    // exists. Voice and enrollment are mutually exclusive; if either is
                    // active this build cannot start and the caller sees busy, not a
                    // permanent failure. Held until the attempt reaches a terminal state.
                    cold_permit = match self.pilot.get() {
                        Some(pilot) => Some(pilot.try_cold().ok_or(RuntimeError::Busy)?),
                        None => None,
                    };
                    if registry.evicted.iter().any(|(key, old)| {
                        resource_key
                            .as_ref()
                            .map_or(old == &version, |current| key.as_ref() == Some(current))
                    }) {
                        self.metrics.increment(super::RuntimeCounter::Reload);
                    }
                    let generation = registry.next_generation;
                    registry.next_generation += 1;
                    let (changed, _) = watch::channel(RuntimeState::Queued);
                    registry.reserved_bytes += bytes;
                    let retained = registry.retained_deployments.contains(&version);
                    registry.entries.insert(
                        version.clone(),
                        Entry {
                            owner: version.clone(),
                            resource_key: resource_key.clone(),
                            retained,
                            physical_admission: None,
                            health_flags: Vec::new(),
                            capabilities: None,
                            generation,
                            state: RuntimeState::Queued,
                            changed,
                            resource: None,
                            error: None,
                            bytes,
                            leases: 0,
                            waiters: 0,
                            idle_since: now,
                            retry_at: now,
                            unload_running: false,
                        },
                    );
                    Some(attempt)
                }
            } else {
                None
            };
            let (existing_total, quota) = registry
                .quotas
                .entry(version.identity.clone())
                .or_insert_with(|| (total, ProviderRuntimeAdmission::new(total, 1)));
            debug_assert_eq!(*existing_total, total);
            let mut quota = quota.clone();
            if let Some(capacity) = global_capacity {
                let (existing, global) = registry
                    .global_quotas
                    .entry(snapshot.kind.clone())
                    .or_insert_with(|| (capacity, ProviderRuntimeAdmission::new(capacity, 1)));
                debug_assert_eq!(*existing, capacity);
                quota = quota.composed(global);
            }
            let entry = registry
                .entries
                .get_mut(&version)
                .expect("entry just registered");
            self.metrics.increment(if start.is_some() {
                super::RuntimeCounter::Miss
            } else if entry.state == RuntimeState::Ready {
                super::RuntimeCounter::Hit
            } else {
                super::RuntimeCounter::Coalesced
            });
            entry.waiters += 1;
            (
                entry.changed.subscribe(),
                entry.generation,
                start,
                quota,
                cold_permit,
            )
        };
        let _waiter = Waiter {
            manager: Arc::clone(self),
            version: version.clone(),
            generation,
            _capacity: capacity,
        };
        let Some(attempt) = start else {
            // Coalesced or hot: a speculative loader slot must not sit idle while this caller
            // waits for an attempt that already owns its own slot.
            drop(preclaimed_load);
            return self
                .wait_for_ready(snapshot, version, generation, quota, changes, deadline)
                .await;
        };
        {
            let manager = Arc::clone(self);
            let version = version.clone();
            let build_snapshot = snapshot.clone();
            let measure = profile.fingerprint.map(|fingerprint| Measure {
                fingerprint,
                solo: unlearned,
                reserved: bytes,
            });
            let physical_quota = if resource_key.is_some() {
                ProviderRuntimeAdmission::new(physical_total, 1)
            } else {
                quota.clone()
            };
            tokio::spawn(async move {
                manager
                    .build(
                        version,
                        generation,
                        build_snapshot,
                        physical_quota,
                        attempt,
                        preclaimed_load,
                        cold_permit,
                        draft_secrets,
                        measure,
                    )
                    .await;
            });
        }
        self.wait_for_ready(snapshot, version, generation, quota, changes, deadline)
            .await
    }

    /// `Readmit` means the entry this caller joined was unloaded or replaced while it waited,
    /// so the caller should admit the version again rather than report it unavailable.
    async fn wait_for_ready(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        generation: u64,
        quota: ProviderRuntimeAdmission,
        mut changes: watch::Receiver<RuntimeState>,
        deadline: Instant,
    ) -> Result<Joined, RuntimeError> {
        let wait = async {
            loop {
                {
                    let mut registry = self.registry.lock().expect("runtime registry poisoned");
                    let Some(entry) = registry.entries.get(&version) else {
                        return Ok(Joined::Readmit);
                    };
                    if entry.generation != generation {
                        return Ok(Joined::Readmit);
                    }
                    if entry.state == RuntimeState::Ready && !entry.healthy() {
                        let owner = entry.owner.clone();
                        registry.quarantine(&owner, "unhealthy");
                    }
                    let entry = registry
                        .entries
                        .get_mut(&version)
                        .expect("entry checked above");
                    match entry.state {
                        RuntimeState::Ready => {
                            if !self.gate.is_open() {
                                return Err(RuntimeError::ShuttingDown);
                            }
                            let resource =
                                entry.resource.clone().ok_or(RuntimeError::Unavailable)?;
                            entry.leases += 1;
                            return Ok(Joined::Lease(ResourceLease(Arc::new(LeaseLifetime {
                                manager: Arc::clone(self),
                                snapshot: snapshot.clone(),
                                quota: quota.clone(),
                                version: version.clone(),
                                generation,
                                resource,
                            }))));
                        }
                        RuntimeState::Failed | RuntimeState::Quarantined => {
                            return Err(entry.error.unwrap_or(RuntimeError::Unavailable));
                        }
                        RuntimeState::Cold => return Ok(Joined::Readmit),
                        // Draining finishes as removal (admit again) or quarantine (error).
                        RuntimeState::Queued | RuntimeState::Loading | RuntimeState::Draining => {}
                    }
                }
                tokio::select! {
                    _ = self.stopping.cancelled() => return Err(RuntimeError::ShuttingDown),
                    // A dropped sender means the entry was removed; the next pass observes it.
                    changed = changes.changed() => if changed.is_err() { return Ok(Joined::Readmit); },
                }
            }
        };
        timeout_at(deadline, wait)
            .await
            .map_err(|_| RuntimeError::Timeout)?
    }

    #[allow(clippy::too_many_arguments)] // cold_permit rides the attempt to its terminal ack.
    async fn build(
        self: Arc<Self>,
        version: ProviderVersion,
        generation: u64,
        snapshot: DesiredProvider,
        quota: ProviderRuntimeAdmission,
        attempt: OwnedSemaphorePermit,
        preclaimed_load: Option<OwnedSemaphorePermit>,
        cold_permit: Option<PilotPermit>,
        draft_secrets: Option<Arc<dyn crate::database::secrets::SecretResolver>>,
        measure: Option<Measure>,
    ) {
        let started = Instant::now();
        // A fingerprint with nothing learned is measured with every loader slot held, so no other
        // build inflates its RSS delta. A speculative build releases its single slot first rather
        // than holding it while waiting for the rest, which two speculative builds could never
        // finish.
        let permits = match &measure {
            Some(measure) if measure.solo => {
                u32::try_from(self.limits.max_parallel_loads).unwrap_or(u32::MAX)
            }
            _ => 1,
        };
        let load = if permits == 1 && preclaimed_load.is_some() {
            preclaimed_load
        } else {
            drop(preclaimed_load);
            tokio::select! {
                permit = self.loads.clone().acquire_many_owned(permits) => permit.ok(),
                _ = self.stopping.cancelled() => None,
            }
        };
        if !self.gate.is_open() || load.is_none() {
            self.complete(
                &version,
                generation,
                Err(RuntimeError::ShuttingDown),
                None,
                Some(attempt),
                started,
                cold_permit,
            );
            return;
        }
        {
            let mut registry = self.registry.lock().expect("runtime registry poisoned");
            registry.build_attempts += 1;
            for entry in registry
                .entries
                .values_mut()
                .filter(|entry| entry.owner == version)
            {
                if entry.owner == version && entry.bytes > 0 {
                    self.metrics
                        .observe(super::RuntimePhase::Queue, entry.idle_since.elapsed());
                }
                entry.state = RuntimeState::Loading;
                entry.changed.send_replace(RuntimeState::Loading);
            }
        }
        let builder = Arc::clone(&self.builder);
        let manager = Arc::clone(&self);
        let native_version = version.clone();
        let runtime = tokio::runtime::Handle::current();
        let sampler = measure
            .is_some()
            .then(|| self.probe_warnings.sampler(&self.probe))
            .flatten();
        // A bounded native thread owns completion and permits directly. Aborting an async
        // executor cannot lose completion, and Tokio shutdown does not wait past our deadline.
        let spawn = std::thread::Builder::new()
            .name("provider-load".into())
            .spawn(move || {
                let _context = runtime.enter();
                let _timer = manager.metrics.timer(super::RuntimePhase::Build);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !manager.gate.is_open() {
                        return Err(RuntimeError::ShuttingDown);
                    }
                    // Assets are ensured here for every acquisition, not just speculative ones.
                    // A build only resolves paths, so skipping this would hand it a model that is
                    // not on disk and fail the request instead of fetching it.
                    let prepared = builder.prepare_artifacts(&snapshot)?;
                    match draft_secrets {
                        Some(secrets) => {
                            builder.build_draft(&snapshot, prepared, quota, secrets.as_ref())
                        }
                        None => builder.build(&snapshot, prepared, quota),
                    }
                }))
                .unwrap_or(Err(RuntimeError::Quarantined));
                let measured = outcome
                    .is_ok()
                    .then(|| sampler.and_then(super::memory::RssSampler::finish))
                    .flatten();
                manager.complete(
                    &native_version,
                    generation,
                    outcome,
                    load,
                    Some(attempt),
                    started,
                    cold_permit,
                );
                if let (Some(measure), Some(growth)) = (measure, measured)
                    && manager.state(&native_version) == RuntimeState::Ready
                {
                    manager.learn(&snapshot, &measure, growth);
                }
            });
        if spawn.is_err() {
            self.complete(
                &version,
                generation,
                Err(RuntimeError::Unavailable),
                None,
                None,
                started,
                None,
            );
        }
    }

    #[allow(clippy::too_many_arguments)] // cold_permit releases the pilot on terminal ack.
    fn complete(
        &self,
        version: &ProviderVersion,
        generation: u64,
        outcome: Result<Arc<dyn RuntimeResource>, RuntimeError>,
        load: Option<OwnedSemaphorePermit>,
        attempt: Option<OwnedSemaphorePermit>,
        started: Instant,
        cold_permit: Option<PilotPermit>,
    ) {
        // Terminal acknowledgement: the cold-preparation right is released before the
        // terminal state is published, so a waiter that observes Ready/Failed also
        // observes a free pilot (no window where voice sees a stale busy).
        drop(cold_permit);
        let metadata = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            outcome.as_ref().ok().map(|resource| {
                (
                    resource.capabilities(),
                    resource.health_flags(),
                    resource.resource_key(),
                    resource.physical_admission(),
                    resource.readiness(),
                    resource.materialization_timings(),
                )
            })
        }));
        let metadata_failed = metadata.is_err();
        let (capabilities, health_flags, actual_key, physical_admission, readiness, timings) =
            metadata.ok().flatten().unwrap_or_else(|| {
                (
                    None,
                    Vec::new(),
                    None,
                    None,
                    Default::default(),
                    Default::default(),
                )
            });
        if !metadata_failed {
            self.metrics
                .observe(super::RuntimePhase::WorkerInit, readiness.initialization);
            self.metrics
                .observe(super::RuntimePhase::Warmup, readiness.warmup);
            self.metrics.observe(
                super::RuntimePhase::ArtifactPrepare,
                timings.artifact_prepare,
            );
            self.metrics
                .observe(super::RuntimePhase::ArtifactVerify, timings.artifact_verify);
            self.metrics.observe(
                super::RuntimePhase::ProviderContract,
                timings.provider_contract,
            );
        }
        self.metrics
            .observe(super::RuntimePhase::RuntimeTotal, started.elapsed());
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let Some(entry) = registry.entries.get_mut(version) else {
            return;
        };
        if entry.generation != generation {
            return;
        }
        let mut released = 0;
        match outcome {
            Ok(resource) => {
                let invalid =
                    metadata_failed || (actual_key.is_some() && actual_key != entry.resource_key);
                self.metrics.increment(if invalid {
                    super::RuntimeCounter::BuildFailure
                } else {
                    super::RuntimeCounter::BuildSuccess
                });
                entry.physical_admission = physical_admission;
                entry.health_flags = health_flags;
                entry.capabilities = capabilities;
                entry.resource = Some(resource);
                entry.state = if invalid {
                    log_quarantine(version, "invalid_metadata");
                    entry.error = Some(RuntimeError::Quarantined);
                    RuntimeState::Quarantined
                } else {
                    RuntimeState::Ready
                };
                entry.idle_since = Instant::now();
            }
            Err(RuntimeError::Quarantined) => {
                // Cleanup is uncertain, so the reservation stays and this version is refused.
                // The attempt itself has returned, so its loader capacity is released below
                // and other providers or revisions can still be materialized.
                log_quarantine(version, "build_uncleaned");
                self.metrics.increment(super::RuntimeCounter::BuildFailure);
                entry.state = RuntimeState::Quarantined;
                entry.error = Some(RuntimeError::Quarantined);
            }
            Err(error) => {
                self.metrics.increment(super::RuntimeCounter::BuildFailure);
                entry.state = RuntimeState::Failed;
                entry.error = Some(error);
                entry.retry_at =
                    Instant::now() + Duration::from_millis(self.limits.failure_cooldown_ms);
                released = entry.bytes;
                entry.bytes = 0;
            }
        }
        // Return completed native-attempt capacity before publishing its terminal state.
        // A woken admission may immediately acquire the next cold provider with no queue.
        // Keep this inside the registry lock so Ready cannot be observed before release.
        drop(load);
        drop(attempt);
        entry.changed.send_replace(entry.state);
        let metadata = (
            entry.state,
            entry.resource.clone(),
            entry.error,
            entry.retry_at,
            entry.capabilities.clone(),
            entry.health_flags.clone(),
            entry.physical_admission.clone(),
        );
        for (_, alias) in registry
            .entries
            .iter_mut()
            .filter(|(candidate, entry)| **candidate != *version && entry.owner == *version)
        {
            alias.state = metadata.0;
            alias.resource = metadata.1.clone();
            alias.error = metadata.2;
            alias.retry_at = metadata.3;
            alias.capabilities = metadata.4.clone();
            alias.health_flags = metadata.5.clone();
            alias.physical_admission = metadata.6.clone();
            alias.changed.send_replace(alias.state);
        }
        registry.reserved_bytes -= released;
    }

    pub(super) fn release(&self, version: &ProviderVersion, generation: u64) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        if let Some(entry) = registry.entries.get_mut(version)
            && entry.generation == generation
        {
            entry.leases -= 1;
            if entry.leases == 0 {
                entry.idle_since = Instant::now();
            }
        }
    }

    pub(crate) fn prewarm_capacity(&self) -> usize {
        self.limits.max_pending_loads
    }
    pub(crate) fn prewarm_resource_key(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<super::ResourceKey>, RuntimeError> {
        self.builder.resource_key(snapshot)
    }
    pub(crate) fn stopping_token(&self) -> CancellationToken {
        self.stopping.clone()
    }
    /// Speculation never queues for admission: explicit FIFO waiters are served first. Only the
    /// build of a fingerprint with nothing learned may still wait for every loader slot (M8).
    pub(crate) async fn acquire_speculative(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) {
            return Err(RuntimeError::Configuration);
        }
        if self.accounting().waiters > 0 {
            return Err(RuntimeError::Busy);
        }
        let load = self
            .loads
            .clone()
            .try_acquire_owned()
            .map_err(|_| RuntimeError::Busy)?;
        let version = if snapshot.id == 0 {
            deployment_version(&snapshot)
        } else {
            ProviderVersion::database(snapshot.id, snapshot.revision)
        };
        let admission = Admission {
            preclaimed_load: Some(load),
            draft_secrets: None,
            evict_on_pressure: false,
            speculative: true,
        };
        self.acquire_admitted(snapshot, version, self.admission_deadline(), admission)
            .await
    }

    pub fn retain_deployment(&self, version: &ProviderVersion) -> Result<(), RuntimeError> {
        if !matches!(version.identity, super::ProviderIdentity::Deployment { .. }) {
            return Err(RuntimeError::Configuration);
        }
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let entry = registry
            .entries
            .get_mut(version)
            .ok_or(RuntimeError::Unavailable)?;
        if entry.state != RuntimeState::Ready || !entry.healthy() {
            return Err(RuntimeError::Unavailable);
        }
        entry.retained = true;
        registry.retained_deployments.insert(version.clone());
        Ok(())
    }
    pub fn deployment_ready(&self, kind: &str, key: &str) -> bool {
        let version = ProviderVersion {
            identity: super::ProviderIdentity::Deployment {
                kind: kind.into(),
                key: key.into(),
            },
            revision: 1,
        };
        self.registry
            .lock()
            .expect("runtime registry poisoned")
            .entries
            .get(&version)
            .is_some_and(|entry| entry.state == RuntimeState::Ready && entry.healthy())
    }

    pub fn deployment_llm_runtime(&self, key: &str) -> Option<Arc<crate::workers::LlmRuntime>> {
        let version = ProviderVersion {
            identity: super::ProviderIdentity::Deployment {
                kind: "llm".into(),
                key: key.into(),
            },
            revision: 1,
        };
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let entry = registry
            .entries
            .get(&version)
            .filter(|entry| entry.state == RuntimeState::Ready && entry.healthy())?;
        entry.resource.as_ref()?.runtimes()?.llm.get(key).cloned()
    }

    pub fn admission_deadline(&self) -> Instant {
        Instant::now() + Duration::from_millis(self.limits.admission_timeout_ms)
    }

    /// Metadata-only inspection. It neither resolves credentials nor refreshes cache usage.
    pub fn inspect(&self, provider_id: i64, desired_revision: i64) -> super::RuntimeInspection {
        self.inspect_version(&ProviderVersion::database(provider_id, desired_revision))
    }
    pub(crate) fn inspect_version(&self, version: &ProviderVersion) -> super::RuntimeInspection {
        let desired_revision = version.revision;
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let desired = registry.entries.get(version);
        let mut ready_revisions: Vec<_> = registry
            .entries
            .iter()
            .filter(|(candidate, entry)| {
                candidate.identity == version.identity
                    && entry.state == RuntimeState::Ready
                    && entry.healthy()
            })
            .map(|(version, _)| version.revision)
            .collect();
        ready_revisions.sort_unstable();
        super::RuntimeInspection {
            desired_revision,
            desired_state: desired.map_or(RuntimeState::Cold, |entry| {
                if entry.state == RuntimeState::Ready && !entry.healthy() {
                    RuntimeState::Quarantined
                } else {
                    entry.state
                }
            }),
            ready_revisions,
            can_prepare: self.gate.is_open() && !self.stopping.is_cancelled(),
            failure_code: desired.and_then(|entry| {
                if entry.state == RuntimeState::Ready && !entry.healthy() {
                    Some(RuntimeError::Quarantined.to_string())
                } else {
                    entry.error.map(|error| error.to_string())
                }
            }),
        }
    }

    pub fn ready_capabilities(&self, provider_id: i64, revision: i64) -> Option<serde_json::Value> {
        self.ready_capabilities_version(&ProviderVersion::database(provider_id, revision))
    }

    pub fn ready_capabilities_version(
        &self,
        version: &ProviderVersion,
    ) -> Option<serde_json::Value> {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        registry
            .entries
            .get(version)
            .filter(|entry| entry.state == RuntimeState::Ready && entry.healthy())
            .and_then(|entry| entry.capabilities.clone())
    }

    pub(super) fn begin_drains(
        &self,
        expired_only: bool,
        max_drains: Option<usize>,
    ) -> Vec<IdleDrain> {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let now = Instant::now();
        // Health is observed here too, so an unhealthy resource nobody acquires still drains.
        // Aliases share the owner's health flags, so checking owners covers every alias.
        let unhealthy: Vec<_> = registry
            .entries
            .iter()
            .filter(|(version, entry)| {
                **version == entry.owner && entry.state == RuntimeState::Ready && !entry.healthy()
            })
            .map(|(version, _)| version.clone())
            .collect();
        for owner in &unhealthy {
            registry.quarantine(owner, "unhealthy");
        }
        let mut candidates: Vec<_> = registry
            .entries
            .iter()
            .filter(|(version, entry)| {
                // Retention keeps a usable default resident; a quarantined one is useless, so
                // it drains and the next acquisition rebuilds and retains it again.
                let quarantined = entry.state == RuntimeState::Quarantined;
                **version == entry.owner
                    && entry
                        .resource
                        .as_ref()
                        .is_some_and(|resource| resource.unload_ready())
                    && !entry.unload_running
                    && matches!(entry.state, RuntimeState::Ready | RuntimeState::Quarantined)
                    && registry
                        .entries
                        .values()
                        .filter(|alias| alias.owner == **version)
                        .all(|alias| {
                            alias.leases == 0
                                && alias.waiters == 0
                                && (!alias.retained || quarantined || self.stopping.is_cancelled())
                                && (!expired_only
                                    || now.duration_since(alias.idle_since)
                                        >= Duration::from_millis(self.limits.idle_ttl_ms))
                        })
            })
            .map(|(version, owner_entry)| {
                let idle = registry
                    .entries
                    .values()
                    .filter(|entry| entry.owner == *version)
                    .map(|entry| entry.idle_since)
                    .max()
                    .expect("owner exists");
                (
                    version.clone(),
                    owner_entry.state == RuntimeState::Quarantined,
                    idle,
                )
            })
            .collect();
        candidates.sort_by_key(|(_, quarantined, idle)| (*quarantined, *idle));
        if let Some(limit) = max_drains {
            candidates.truncate(limit);
        }
        let mut drains = Vec::with_capacity(candidates.len());
        for (version, _, _) in candidates {
            let entry = registry.entries.get(&version).expect("owner exists");
            let drain = IdleDrain {
                version: version.clone(),
                generation: entry.generation,
                resource: entry.resource.clone().expect("resource exists"),
            };
            for alias in registry
                .entries
                .values_mut()
                .filter(|entry| entry.owner == version)
            {
                alias.state = RuntimeState::Draining;
                alias.unload_running = true;
                alias.changed.send_replace(RuntimeState::Draining);
            }
            drains.push(drain);
        }
        drains
    }

    pub(super) fn finish_drain(
        &self,
        version: &ProviderVersion,
        generation: u64,
        acknowledged: bool,
    ) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let Some(entry) = registry.entries.get_mut(version) else {
            return;
        };
        if entry.generation != generation {
            return;
        }
        if !acknowledged {
            let now = Instant::now();
            for entry in registry
                .entries
                .values_mut()
                .filter(|entry| entry.owner == *version)
            {
                entry.unload_running = false;
                entry.idle_since = now;
            }
            registry.quarantine(version, "unload_failed");
            return;
        }
        let bytes = entry.bytes;
        let key = entry.resource_key.clone();
        if registry.evicted.len() >= self.limits.max_version_entries {
            registry.evicted.pop_front();
        }
        registry.evicted.push_back((key, version.clone()));
        registry.entries.retain(|_, entry| {
            if entry.owner == *version {
                entry.changed.send_replace(RuntimeState::Cold);
                false
            } else {
                true
            }
        });
        registry.reserved_bytes -= bytes;
        self.metrics.increment(super::RuntimeCounter::Eviction);
    }

    pub(super) fn drain_timeout(&self, version: &ProviderVersion, generation: u64) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        // Aliases copy their owner's generation, so fencing on the owner covers them.
        let running = registry
            .entries
            .get(version)
            .is_some_and(|entry| entry.generation == generation && entry.unload_running);
        if running {
            registry.quarantine(version, "unload_timeout");
        }
    }

    /// Whether every remaining reservation belongs to a quarantined build nothing can unload.
    pub(super) fn only_unreclaimable_reserved(&self) -> bool {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        registry.reserved_bytes == registry.unreclaimable_bytes()
    }

    pub fn close(&self) {
        self.gate.close();
        self.stopping.cancel();
    }

    pub fn state(&self, version: &ProviderVersion) -> RuntimeState {
        self.registry
            .lock()
            .expect("runtime registry poisoned")
            .entries
            .get(version)
            .map_or(RuntimeState::Cold, |entry| entry.state)
    }
    pub fn metrics(&self) -> &Arc<super::RuntimeMetrics> {
        &self.metrics
    }

    /// Bounded identities for joining aggregate status against current desired rows.
    pub(crate) fn tracked_database_ids(&self) -> Vec<i64> {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let mut ids: Vec<_> = registry
            .entries
            .keys()
            .filter_map(|version| match version.identity {
                super::ProviderIdentity::Database(id) => Some(id),
                _ => None,
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
    pub fn accounting(&self) -> RuntimeAccounting {
        let available_bytes = self.probe.available_bytes();
        let registry = self.registry.lock().expect("runtime registry poisoned");
        RuntimeAccounting {
            version_entries: registry.entries.len(),
            logical_inference_usage: registry
                .quotas
                .values()
                .map(|(_, quota)| quota.view_usage())
                .sum(),
            global_inference_usage: registry
                .global_quotas
                .values()
                .map(|(_, quota)| quota.view_usage())
                .sum(),
            physical_inference_usage: registry
                .entries
                .iter()
                .filter(|(version, entry)| **version == entry.owner)
                .filter_map(|(_, entry)| entry.physical_admission.as_ref())
                .map(|quota| quota.view_usage())
                .sum(),
            available_bytes,
            reserved_build_bytes: registry
                .entries
                .values()
                .filter(|entry| matches!(entry.state, RuntimeState::Queued | RuntimeState::Loading))
                .map(|entry| entry.bytes)
                .sum(),
            draining_bytes: registry
                .entries
                .values()
                .filter(|entry| entry.state == RuntimeState::Draining)
                .map(|entry| entry.bytes)
                .sum(),
            quarantined_bytes: registry
                .entries
                .values()
                .filter(|entry| entry.state == RuntimeState::Quarantined)
                .map(|entry| entry.bytes)
                .sum(),
            reserved_bytes: registry.reserved_bytes,
            budget_bytes: self.budget_bytes,
            learned_estimates: self
                .learned
                .lock()
                .expect("learned estimates poisoned")
                .len(),
            resources: registry
                .entries
                .values()
                .filter(|entry| entry.bytes > 0)
                .count(),
            active_leases: registry.entries.values().map(|entry| entry.leases).sum(),
            waiters: registry.entries.values().map(|entry| entry.waiters).sum(),
            build_attempts: registry.build_attempts,
        }
    }
}

pub(super) struct IdleDrain {
    pub version: ProviderVersion,
    pub generation: u64,
    pub resource: Arc<dyn RuntimeResource>,
}

/// What a build needs to turn its RSS growth into a learned estimate.
struct Measure {
    fingerprint: String,
    /// Nothing is learned for this fingerprint yet, so the build runs without other builds.
    solo: bool,
    /// Bytes the entry reserved at admission.
    reserved: u64,
}

/// How one acquisition is admitted. Explicit callers evict under memory pressure; speculative
/// prewarm brings its own loader slot and gives up instead of evicting.
struct Admission {
    preclaimed_load: Option<OwnedSemaphorePermit>,
    draft_secrets: Option<Arc<dyn crate::database::secrets::SecretResolver>>,
    evict_on_pressure: bool,
    speculative: bool,
}
impl Admission {
    fn explicit() -> Self {
        Self {
            preclaimed_load: None,
            draft_secrets: None,
            evict_on_pressure: true,
            speculative: false,
        }
    }
}

/// Outcome of joining one entry: a lease, or a request to admit the version again because the
/// joined entry was unloaded or replaced while this caller waited.
enum Joined {
    Lease(ResourceLease),
    Readmit,
    /// Real OS memory cannot hold the new runtime; evicting bookkeeping entries would not help.
    OsMemoryShort,
}

/// Identity rules shared by every acquisition path: database rows have positive ids and
/// revisions; deployment defaults and drafts use id 0 and exist only at revision 1.
fn valid_snapshot(snapshot: &DesiredProvider) -> bool {
    bounded_snapshot(snapshot)
        && snapshot.id >= 0
        && snapshot.revision > 0
        && (snapshot.id != 0 || snapshot.revision == 1)
}

fn deployment_version(snapshot: &DesiredProvider) -> ProviderVersion {
    ProviderVersion {
        identity: super::ProviderIdentity::Deployment {
            kind: snapshot.kind.clone(),
            key: snapshot.key.clone(),
        },
        revision: snapshot.revision,
    }
}

fn bounded_snapshot(snapshot: &DesiredProvider) -> bool {
    !snapshot.key.is_empty()
        && snapshot.key.len() <= 128
        && snapshot.kind.len() <= 16
        && snapshot.adapter.len() <= 64
        && snapshot.config_json.len() <= 65_536
        && snapshot
            .secret_ref
            .as_ref()
            .is_none_or(|value| crate::database::secrets::SecretRef::parse(value.clone()).is_ok())
}
