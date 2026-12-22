//! Admission of one exact version: join, reserve, evict or start a build.
use super::*;

impl ProviderRuntimeManager {
    pub(super) async fn acquire_version_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        deadline: Instant,
        mut preclaimed_load: Option<OwnedSemaphorePermit>,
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
        let RuntimePlan {
            resource_key,
            memory: profile,
            logical_capacity: total,
            physical_capacity: physical_total,
            global_capacity,
        } = self.builder.plan(&snapshot)?;
        let (bytes, unlearned) = self.estimate(&profile);
        let valid_width = |width: usize| (1..=4096).contains(&width);
        if bytes == 0
            || !valid_width(total)
            || !valid_width(physical_total)
            || !global_capacity.is_none_or(valid_width)
        {
            return Err(RuntimeError::Configuration);
        }
        // Read before the registry lock: the probe may block on OS calls.
        let available = self.probe_warnings.available(self.probe.as_ref());
        let (changes, id, start, quota) = {
            let mut registry = self.registry.lock().expect("runtime registry poisoned");
            let now = Instant::now();
            registry.expire(now);
            registry.check_widths(&version.identity, total, &snapshot.kind, global_capacity)?;
            if !registry.versions.contains_key(&version) {
                registry.make_version_room(self.limits.max_version_entries)?;
            }
            let placement = registry.place(
                &version,
                &Demand {
                    key: resource_key.as_ref(),
                    bytes,
                    budget_bytes: self.budget_bytes,
                    max_resources: self.limits.max_resources,
                    available_bytes: available,
                },
            );
            let start = match placement {
                Ok(Placement::Registered) => None,
                Ok(Placement::Share(id)) => {
                    registry.attach(version.clone(), id, now);
                    None
                }
                Ok(Placement::OsMemoryShort { shortfall }) => {
                    return Ok(Joined::OsMemoryShort { shortfall });
                }
                Ok(Placement::Build) => {
                    let permits = self.claim_attempt(preclaimed_load.take())?;
                    self.count_reload(&registry, &version, resource_key.as_ref());
                    registry.insert_queued(version.clone(), resource_key.clone(), bytes, now);
                    Some(permits)
                }
                Err(error) => {
                    if error == RuntimeError::Configuration {
                        tracing::warn!(
                            adapter = %snapshot.adapter,
                            bytes,
                            budget = self.budget_bytes,
                            "provider estimate exceeds the resident budget"
                        );
                    }
                    return Err(error);
                }
            };
            let quota = registry.quota(&version.identity, total, &snapshot.kind, global_capacity);
            let entry = registry
                .versions
                .get_mut(&version)
                .expect("version just registered");
            entry.waiters += 1;
            let id = entry.resource;
            let resource = &registry.resources[&id];
            self.metrics.increment(if start.is_some() {
                super::super::RuntimeCounter::Miss
            } else if resource.state == RuntimeState::Ready {
                super::super::RuntimeCounter::Hit
            } else {
                super::super::RuntimeCounter::Coalesced
            });
            (resource.subscribe(), id, start, quota)
        };
        let _waiter = Waiter {
            manager: Arc::clone(self),
            version: version.clone(),
            resource: id,
            _capacity: capacity,
        };
        // Coalesced or hot: a speculative loader slot must not sit idle while this caller waits for
        // an attempt that already owns its own slot.
        drop(preclaimed_load);
        if let Some(permits) = start {
            let measure = profile.fingerprint.map(|fingerprint| Measure {
                fingerprint,
                solo: unlearned,
                reserved: bytes,
            });
            // A shared physical pool is admitted at its own native width, not at application
            // concurrency, so extra logical views can never run concurrent work on one engine.
            let physical_quota = if resource_key.is_some() {
                ProviderRuntimeAdmission::new(physical_total, 1)
            } else {
                quota.clone()
            };
            tokio::spawn(Arc::clone(self).build(
                id,
                snapshot.clone(),
                physical_quota,
                permits,
                draft_secrets,
                measure,
            ));
        }
        self.wait_for_ready(snapshot, version, id, quota, changes, deadline)
            .await
    }

    /// Claims what a cold build needs before it exists. Voice and enrollment are mutually exclusive
    /// with cold work: if either is active this build cannot start and the caller sees busy, not a
    /// permanent failure.
    fn claim_attempt(
        &self,
        load: Option<OwnedSemaphorePermit>,
    ) -> Result<AttemptPermits, RuntimeError> {
        let attempt = self
            .attempts
            .clone()
            .try_acquire_owned()
            .map_err(|_| RuntimeError::Busy)?;
        let cold = self.pilot.try_cold().ok_or(RuntimeError::Busy)?;
        Ok(AttemptPermits {
            _attempt: attempt,
            load,
            cold: Some(cold),
        })
    }

    fn count_reload(
        &self,
        registry: &Registry,
        version: &ProviderVersion,
        key: Option<&ResourceKey>,
    ) {
        let reload = registry.evicted.iter().any(|(old_key, old)| match key {
            Some(key) => old_key.as_ref() == Some(key),
            None => old == version,
        });
        if reload {
            self.metrics.increment(super::super::RuntimeCounter::Reload);
        }
    }
}
