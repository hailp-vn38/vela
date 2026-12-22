//! Terminal ack of a build attempt and lease release.
use super::*;

impl ProviderRuntimeManager {
    /// Publishes the outcome of one native attempt and returns whether its resource is Ready.
    pub(super) fn complete(
        &self,
        id: ResourceId,
        started: Instant,
        mut permits: Option<AttemptPermits>,
        outcome: Result<Arc<dyn RuntimeResource>, RuntimeError>,
    ) -> bool {
        // The cold-preparation right is released before the terminal state is published, so a
        // waiter that observes Ready/Failed also observes a free pilot (no window where voice
        // sees a stale busy).
        drop(permits.as_mut().and_then(|permits| permits.cold.take()));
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
                super::super::RuntimePhase::ProviderContract,
                timings.provider_contract,
            );
        }
        self.metrics
            .observe(super::super::RuntimePhase::RuntimeTotal, started.elapsed());
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let Some(resource) = registry.resources.get_mut(&id) else {
            return false;
        };
        let mut counter = super::super::RuntimeCounter::BuildFailure;
        match outcome {
            Ok(native) => {
                resource.physical_admission = physical_admission;
                resource.health_flags = health_flags;
                resource.capabilities = capabilities;
                resource.native = Some(native);
                if metadata_failed || (actual_key.is_some() && actual_key != resource.key) {
                    resource.quarantine("invalid_metadata");
                } else {
                    counter = super::super::RuntimeCounter::BuildSuccess;
                    resource.state = RuntimeState::Ready;
                }
            }
            // Cleanup is uncertain, so the reservation stays and this version is refused. The
            // attempt itself has returned, so its loader capacity is released below and other
            // providers or revisions can still be materialized.
            Err(RuntimeError::Quarantined) => resource.quarantine("build_uncleaned"),
            Err(error) => {
                resource.state = RuntimeState::Failed;
                resource.error = Some(error);
                resource.retry_at =
                    Instant::now() + Duration::from_millis(self.limits.failure_cooldown_ms);
                resource.bytes = 0;
            }
        }
        self.metrics.increment(counter);
        // Return completed native-attempt capacity before publishing its terminal state.
        // A woken admission may immediately acquire the next cold provider with no queue.
        // Keep this inside the registry lock so Ready cannot be observed before release.
        drop(permits);
        resource.publish();
        let ready = resource.state == RuntimeState::Ready;
        let now = Instant::now();
        for version in registry
            .versions
            .values_mut()
            .filter(|version| version.resource == id)
        {
            version.idle_since = now;
        }
        ready
    }

    pub(in super::super) fn release(&self, version: &ProviderVersion, id: ResourceId) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        if let Some(version) = registry.versions.get_mut(version)
            && version.resource == id
        {
            version.leases -= 1;
            if version.leases == 0 {
                version.idle_since = Instant::now();
            }
        }
    }
}
