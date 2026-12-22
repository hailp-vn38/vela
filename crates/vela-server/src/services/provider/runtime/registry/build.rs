//! Waiting for a joined entry and running a cold build.
use super::*;

impl ProviderRuntimeManager {
    /// `Readmit` means the resource this caller joined was unloaded or replaced while it waited,
    /// so the caller should admit the version again rather than report it unavailable.
    pub(super) async fn wait_for_ready(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        id: ResourceId,
        quota: ProviderRuntimeAdmission,
        mut changes: watch::Receiver<RuntimeState>,
        deadline: Instant,
    ) -> Result<Joined, RuntimeError> {
        let wait = async {
            loop {
                {
                    let mut registry = self.registry.lock().expect("runtime registry poisoned");
                    if registry
                        .versions
                        .get(&version)
                        .is_none_or(|entry| entry.resource != id)
                    {
                        return Ok(Joined::Readmit);
                    }
                    if registry.resources[&id].turned_unhealthy() {
                        registry.quarantine(id, "unhealthy");
                    }
                    let resource = &registry.resources[&id];
                    match resource.state {
                        RuntimeState::Ready => {
                            if !self.gate.is_open() {
                                return Err(RuntimeError::ShuttingDown);
                            }
                            let native =
                                resource.native.clone().ok_or(RuntimeError::Unavailable)?;
                            registry
                                .versions
                                .get_mut(&version)
                                .expect("version checked above")
                                .leases += 1;
                            return Ok(Joined::Lease(ResourceLease(Arc::new(LeaseLifetime {
                                manager: Arc::clone(self),
                                snapshot: snapshot.clone(),
                                quota: quota.clone(),
                                version: version.clone(),
                                id,
                                native,
                            }))));
                        }
                        RuntimeState::Failed | RuntimeState::Quarantined => {
                            return Err(resource.error.unwrap_or(RuntimeError::Unavailable));
                        }
                        RuntimeState::Cold => return Ok(Joined::Readmit),
                        // Draining finishes as removal (admit again) or quarantine (error).
                        RuntimeState::Queued | RuntimeState::Loading | RuntimeState::Draining => {}
                    }
                }
                tokio::select! {
                    _ = self.stopping.cancelled() => return Err(RuntimeError::ShuttingDown),
                    // A dropped sender means the resource was removed; the next pass observes it.
                    changed = changes.changed() => if changed.is_err() { return Ok(Joined::Readmit); },
                }
            }
        };
        timeout_at(deadline, wait)
            .await
            .map_err(|_| RuntimeError::Timeout)?
    }

    pub(super) async fn build(
        self: Arc<Self>,
        id: ResourceId,
        snapshot: DesiredProvider,
        quota: ProviderRuntimeAdmission,
        mut permits: AttemptPermits,
        draft_secrets: Option<Arc<dyn crate::database::secrets::SecretResolver>>,
        measure: Option<Measure>,
    ) {
        let started = Instant::now();
        // A fingerprint with nothing learned is measured with every loader slot held, so no other
        // build inflates its RSS delta. A speculative build releases its single slot first rather
        // than holding it while waiting for the rest, which two speculative builds could never
        // finish.
        let slots = match &measure {
            Some(measure) if measure.solo => {
                u32::try_from(self.limits.max_parallel_loads).unwrap_or(u32::MAX)
            }
            _ => 1,
        };
        if slots != 1 || permits.load.is_none() {
            permits.load = None;
            permits.load = tokio::select! {
                permit = self.loads.clone().acquire_many_owned(slots) => permit.ok(),
                _ = self.stopping.cancelled() => None,
            };
        }
        if !self.gate.is_open() || permits.load.is_none() {
            self.complete(id, started, Some(permits), Err(RuntimeError::ShuttingDown));
            return;
        }
        {
            let mut registry = self.registry.lock().expect("runtime registry poisoned");
            registry.build_attempts += 1;
            if let Some(resource) = registry.resources.get_mut(&id) {
                self.metrics.observe(
                    super::super::RuntimePhase::Queue,
                    resource.queued_at.elapsed(),
                );
                resource.state = RuntimeState::Loading;
                resource.publish();
            }
        }
        let builder = Arc::clone(&self.builder);
        let manager = Arc::clone(&self);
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
                    // Assets are checked here for every acquisition, not just speculative ones. A
                    // build only resolves paths, so skipping this would report a missing model as
                    // a runtime failure instead of ArtifactsNotReady. Nothing is downloaded here
                    // (ADR 0171).
                    let prepared = builder.prepare_artifacts(&snapshot)?;
                    builder.build(&snapshot, prepared, quota, draft_secrets.as_deref())
                }))
                .unwrap_or(Err(RuntimeError::Quarantined));
                let measured = outcome
                    .is_ok()
                    .then(|| sampler.and_then(super::super::memory::RssSampler::finish))
                    .flatten();
                let ready = manager.complete(id, started, Some(permits), outcome);
                if let (Some(measure), Some(growth), true) = (measure, measured, ready) {
                    manager.learn(&snapshot, &measure, growth);
                }
            });
        if spawn.is_err() {
            // The dropped closure already returned the permits.
            self.complete(id, started, None, Err(RuntimeError::Unavailable));
        }
    }
}
