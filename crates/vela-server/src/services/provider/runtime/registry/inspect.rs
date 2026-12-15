//! Read-only views and deployment retention.
use super::*;

impl ProviderRuntimeManager {
    pub fn retain_deployment(&self, version: &ProviderVersion) -> Result<(), RuntimeError> {
        if !matches!(
            version.identity,
            super::super::ProviderIdentity::Deployment { .. }
        ) {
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
            identity: super::super::ProviderIdentity::Deployment {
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
            identity: super::super::ProviderIdentity::Deployment {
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
        super::super::RuntimeInspection {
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
    pub fn metrics(&self) -> &Arc<super::super::RuntimeMetrics> {
        &self.metrics
    }

    /// Bounded identities for joining aggregate status against current desired rows.
    pub(crate) fn tracked_database_ids(&self) -> Vec<i64> {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let mut ids: Vec<_> = registry
            .entries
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
