//! Admission of one exact version: join, reserve, evict or start a build.
use super::*;

impl ProviderRuntimeManager {
    pub(super) async fn acquire_version_until(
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
        let _timer = self.metrics.timer(super::super::RuntimePhase::Acquisition);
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
                            .saturating_add(super::super::memory::PRESSURE_FLOOR_BYTES)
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
                        self.metrics.increment(super::super::RuntimeCounter::Reload);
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
                super::super::RuntimeCounter::Miss
            } else if entry.state == RuntimeState::Ready {
                super::super::RuntimeCounter::Hit
            } else {
                super::super::RuntimeCounter::Coalesced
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
}
