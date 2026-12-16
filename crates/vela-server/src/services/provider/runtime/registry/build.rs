//! Waiting for a joined entry and running a cold build.
use super::*;

impl ProviderRuntimeManager {
    /// `Readmit` means the entry this caller joined was unloaded or replaced while it waited,
    /// so the caller should admit the version again rather than report it unavailable.
    pub(super) async fn wait_for_ready(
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
    pub(super) async fn build(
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
                    self.metrics.observe(
                        super::super::RuntimePhase::Queue,
                        entry.idle_since.elapsed(),
                    );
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
                let _timer = manager.metrics.timer(super::super::RuntimePhase::Build);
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
                    .then(|| sampler.and_then(super::super::memory::RssSampler::finish))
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
}
