//! Idle drains, unload completion and quarantine on unload timeout.
use super::*;

/// Which unused runtimes a drain may unload.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum DrainScope {
    Idle,
    /// Idle for at least `idle_ttl_ms`, or quarantined: nobody can be waiting to reuse that one.
    Expired,
    /// Idle and holding a local model; unloading a remote client frees almost no RAM.
    IdleLocal,
}

impl ProviderRuntimeManager {
    pub(in super::super) fn begin_drains(
        &self,
        scope: DrainScope,
        max_drains: Option<usize>,
    ) -> Vec<IdleDrain> {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let now = Instant::now();
        // Health is observed here too, so an unhealthy resource nobody acquires still drains.
        let unhealthy: Vec<_> = registry
            .resources
            .iter()
            .filter(|(_, resource)| resource.turned_unhealthy())
            .map(|(id, _)| *id)
            .collect();
        for id in unhealthy {
            registry.quarantine(id, "unhealthy");
        }
        let mut candidates: Vec<_> = registry
            .resources
            .iter()
            .filter(|(id, resource)| self.drainable(&registry, **id, resource, scope, now))
            .map(|(id, resource)| {
                let idle = registry.users(*id).map(|version| version.idle_since).max();
                (resource.state == RuntimeState::Quarantined, idle, *id)
            })
            .collect();
        candidates.sort_unstable();
        if let Some(limit) = max_drains {
            candidates.truncate(limit);
        }
        candidates
            .into_iter()
            .map(|(_, _, id)| registry.begin_drain(id))
            .collect()
    }

    /// The drain of the quarantined resource behind `version`, if nobody uses it any more. Its
    /// version is refused while it stays resident, so an acquisition starts by clearing it.
    pub(in super::super) fn begin_recovery(&self, version: &ProviderVersion) -> Option<IdleDrain> {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let id = registry.versions.get(version)?.resource;
        if registry.resources[&id].turned_unhealthy() {
            registry.quarantine(id, "unhealthy");
        }
        let resource = &registry.resources[&id];
        let recoverable = resource.state == RuntimeState::Quarantined
            && self.drainable(&registry, id, resource, DrainScope::Idle, Instant::now());
        recoverable.then(|| registry.begin_drain(id))
    }

    /// Whether the resource is one nobody uses and `scope` allows unloading.
    fn drainable(
        &self,
        registry: &Registry,
        id: ResourceId,
        resource: &Resource,
        scope: DrainScope,
        now: Instant,
    ) -> bool {
        let idle_ttl = Duration::from_millis(self.limits.idle_ttl_ms);
        !resource.unload_running
            && matches!(
                resource.state,
                RuntimeState::Ready | RuntimeState::Quarantined
            )
            && (scope != DrainScope::IdleLocal || resource.key.is_some())
            && registry.users(id).all(|version| {
                version.unused()
                    && (scope != DrainScope::Expired
                        || resource.state == RuntimeState::Quarantined
                        || now.duration_since(version.idle_since) >= idle_ttl)
            })
            // Last: this asks the resource itself, whose locks a running unload holds.
            && resource
                .native
                .as_ref()
                .is_some_and(|native| native.unload_ready())
    }

    /// Bytes reserved by idle local runtimes, the most that unloading all of them can free.
    pub(in super::super) fn idle_local_bytes(&self) -> u64 {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        let now = Instant::now();
        registry
            .resources
            .iter()
            .filter(|(id, resource)| {
                self.drainable(&registry, **id, resource, DrainScope::IdleLocal, now)
            })
            .map(|(_, resource)| resource.bytes)
            .sum()
    }

    pub(in super::super) fn finish_drain(&self, id: ResourceId, acknowledged: bool) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        if acknowledged {
            let Some(resource) = registry.remove(id) else {
                return;
            };
            if registry.evicted.len() >= self.limits.max_version_entries {
                registry.evicted.pop_front();
            }
            registry
                .evicted
                .push_back((resource.key, resource.built_for));
            self.metrics
                .increment(super::super::RuntimeCounter::Eviction);
        } else if let Some(resource) = registry.resources.get_mut(&id) {
            resource.unload_running = false;
            registry.quarantine(id, "unload_failed");
        }
    }

    /// The caller stopped waiting; the unload itself still runs and may acknowledge later.
    pub(in super::super) fn drain_timeout(&self, id: ResourceId) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        if registry
            .resources
            .get(&id)
            .is_some_and(|resource| resource.unload_running)
        {
            registry.quarantine(id, "unload_timeout");
        }
    }

    /// Whether every remaining reservation belongs to a quarantined build nothing can unload.
    pub(in super::super) fn only_unreclaimable_reserved(&self) -> bool {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        registry.reserved_bytes() == registry.unreclaimable_bytes()
    }
}
