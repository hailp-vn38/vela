//! Read-only views.
use super::*;

impl ProviderRuntimeManager {
    pub fn admission_deadline(&self) -> Instant {
        Instant::now() + Duration::from_millis(self.limits.admission_timeout_ms)
    }

    /// Metadata-only inspection. It neither resolves credentials nor refreshes cache usage.
    pub fn inspect(
        &self,
        provider_id: i64,
        desired_revision: i64,
    ) -> super::super::RuntimeInspection {
        self.inspect_version(&ProviderVersion::database(provider_id, desired_revision))
    }
    pub(crate) fn inspect_version(
        &self,
        version: &ProviderVersion,
    ) -> super::super::RuntimeInspection {
        let desired_revision = version.revision;
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let desired = registry.resource_of(version);
        let mut ready_revisions: Vec<_> = registry
            .versions
            .iter()
            .filter(|(candidate, entry)| {
                candidate.identity == version.identity
                    && registry.resources[&entry.resource].usable()
            })
            .map(|(version, _)| version.revision)
            .collect();
        ready_revisions.sort_unstable();
        let unhealthy = desired.is_some_and(Resource::turned_unhealthy);
        super::super::RuntimeInspection {
            desired_revision,
            desired_state: match desired {
                _ if unhealthy => RuntimeState::Quarantined,
                Some(resource) => resource.state,
                None => RuntimeState::Cold,
            },
            ready_revisions,
            can_prepare: self.gate.is_open() && !self.stopping.is_cancelled(),
            failure_code: if unhealthy {
                Some(RuntimeError::Quarantined.to_string())
            } else {
                desired.and_then(|resource| resource.error.map(|error| error.to_string()))
            },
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
            .resource_of(version)
            .filter(|resource| resource.usable())
            .and_then(|resource| resource.capabilities.clone())
    }

    pub fn close(&self) {
        self.gate.close();
        self.stopping.cancel();
    }

    pub fn state(&self, version: &ProviderVersion) -> RuntimeState {
        self.registry
            .lock()
            .expect("runtime registry poisoned")
            .resource_of(version)
            .map_or(RuntimeState::Cold, |resource| resource.state)
    }
    pub fn metrics(&self) -> &Arc<super::super::RuntimeMetrics> {
        &self.metrics
    }

    /// Bounded identities for joining aggregate status against current desired rows.
    pub(crate) fn tracked_database_ids(&self) -> Vec<i64> {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let mut ids: Vec<_> = registry
            .versions
            .keys()
            .filter_map(|version| match version.identity {
                super::super::ProviderIdentity::Database(id) => Some(id),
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
            version_entries: registry.versions.len(),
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
                .resources
                .values()
                .filter_map(|resource| resource.physical_admission.as_ref())
                .map(|quota| quota.view_usage())
                .sum(),
            available_bytes,
            reserved_build_bytes: registry.bytes_in(&[RuntimeState::Queued, RuntimeState::Loading]),
            draining_bytes: registry.bytes_in(&[RuntimeState::Draining]),
            quarantined_bytes: registry.bytes_in(&[RuntimeState::Quarantined]),
            reserved_bytes: registry.reserved_bytes(),
            budget_bytes: self.budget_bytes,
            learned_estimates: self
                .learned
                .lock()
                .expect("learned estimates poisoned")
                .len(),
            resources: registry.reserved_resources(),
            active_leases: registry.versions.values().map(|entry| entry.leases).sum(),
            waiters: registry.versions.values().map(|entry| entry.waiters).sum(),
            build_attempts: registry.build_attempts,
        }
    }
}
