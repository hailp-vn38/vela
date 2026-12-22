//! Construction, memory estimates and learning.
use super::*;

impl ProviderRuntimeManager {
    /// A manager whose learned estimates live only in this process.
    pub fn new(
        limits: RuntimeLimits,
        builder: Arc<dyn RuntimeMaterializer>,
        gate: Arc<AdmissionGate>,
        probe: Arc<dyn super::super::MemoryProbe>,
    ) -> Result<Arc<Self>, RuntimeError> {
        Self::with_estimate_store(
            limits,
            builder,
            gate,
            probe,
            Arc::new(super::super::MemoryEstimateStore::default()),
        )
    }

    pub fn with_estimate_store(
        limits: RuntimeLimits,
        builder: Arc<dyn RuntimeMaterializer>,
        gate: Arc<AdmissionGate>,
        probe: Arc<dyn super::super::MemoryProbe>,
        store: Arc<dyn super::super::EstimateStore>,
    ) -> Result<Arc<Self>, RuntimeError> {
        limits.validate()?;
        if probe.limit_bytes().is_none() {
            tracing::warn!(
                "os memory unreadable; resident budget uses configured or fallback value"
            );
        }
        let budget_bytes =
            super::super::memory::resolve_budget(probe.as_ref(), limits.max_resident_bytes);
        let manager = Arc::new(Self {
            metrics: Arc::new(super::super::RuntimeMetrics::default()),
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
                    tokio::select! { _ = stopping.cancelled() => break, _ = tokio::time::sleep(super::super::memory::PRESSURE_CHECK_INTERVAL) => {} }
                    let Some(manager) = weak.upgrade() else { break };
                    manager.relieve_memory_pressure().await;
                }
            });
        }
        Ok(manager)
    }

    /// Bytes admission reserves for a provider, and whether its fingerprint has nothing learned.
    ///
    /// The configured override wins, then the learned value (never below a share of the
    /// default, and never above the budget, so it cannot make an adapter permanently
    /// unadmittable), then the default. Reads only memory.
    pub(super) fn estimate(&self, profile: &super::super::MemoryProfile) -> (u64, bool) {
        let learned = profile.fingerprint.as_ref().and_then(|fingerprint| {
            let learned = (*self
                .learned
                .lock()
                .expect("learned estimates poisoned")
                .get(fingerprint)?)
            .max(profile.default_bytes / super::super::memory::LEARNED_FLOOR_DIVISOR);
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
    pub(super) fn learn(&self, snapshot: &DesiredProvider, measure: &Measure, growth: u64) {
        let measured = super::super::memory::measured_bytes(growth);
        if measured > measure.reserved {
            tracing::warn!(
                adapter = %snapshot.adapter,
                reserved_bytes = measure.reserved,
                measured_bytes = measured,
                "provider runtime used more memory than it reserved"
            );
            self.metrics
                .increment(super::super::RuntimeCounter::EstimateExceeded);
        }
        let learned = super::super::memory::learned_bytes(measured);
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
}
