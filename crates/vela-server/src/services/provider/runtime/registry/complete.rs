//! Terminal ack of a build attempt and lease release.
use super::*;

impl ProviderRuntimeManager {
    #[allow(clippy::too_many_arguments)] // cold_permit releases the pilot on terminal ack.
    pub(super) fn complete(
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
            self.metrics.observe(
                super::super::RuntimePhase::WorkerInit,
                readiness.initialization,
            );
            self.metrics
                .observe(super::super::RuntimePhase::Warmup, readiness.warmup);
            self.metrics.observe(
                super::super::RuntimePhase::ArtifactPrepare,
                timings.artifact_prepare,
            );
            self.metrics.observe(
                super::super::RuntimePhase::ArtifactVerify,
                timings.artifact_verify,
            );
            self.metrics.observe(
                super::super::RuntimePhase::ProviderContract,
                timings.provider_contract,
            );
        }
        self.metrics
            .observe(super::super::RuntimePhase::RuntimeTotal, started.elapsed());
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
                    super::super::RuntimeCounter::BuildFailure
                } else {
                    super::super::RuntimeCounter::BuildSuccess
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
                self.metrics
                    .increment(super::super::RuntimeCounter::BuildFailure);
                entry.state = RuntimeState::Quarantined;
                entry.error = Some(RuntimeError::Quarantined);
            }
            Err(error) => {
                self.metrics
                    .increment(super::super::RuntimeCounter::BuildFailure);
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

    pub(in super::super) fn release(&self, version: &ProviderVersion, generation: u64) {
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
}
