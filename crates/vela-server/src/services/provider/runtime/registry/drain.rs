//! Idle drains, unload completion and quarantine on unload timeout.
use super::*;

impl ProviderRuntimeManager {
    pub(in super::super) fn begin_drains(
        &self,
        expired_only: bool,
        max_drains: Option<usize>,
    ) -> Vec<IdleDrain> {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let now = Instant::now();
        // Health is observed here too, so an unhealthy resource nobody acquires still drains.
        // Aliases share the owner's health flags, so checking owners covers every alias.
        let unhealthy: Vec<_> = registry
            .entries
            .iter()
            .filter(|(version, entry)| {
                **version == entry.owner && entry.state == RuntimeState::Ready && !entry.healthy()
            })
            .map(|(version, _)| version.clone())
            .collect();
        for owner in &unhealthy {
            registry.quarantine(owner, "unhealthy");
        }
        let mut candidates: Vec<_> = registry
            .entries
            .iter()
            .filter(|(version, entry)| {
                // Retention keeps a usable default resident; a quarantined one is useless, so
                // it drains and the next acquisition rebuilds and retains it again.
                let quarantined = entry.state == RuntimeState::Quarantined;
                **version == entry.owner
                    && entry
                        .resource
                        .as_ref()
                        .is_some_and(|resource| resource.unload_ready())
                    && !entry.unload_running
                    && matches!(entry.state, RuntimeState::Ready | RuntimeState::Quarantined)
                    && registry
                        .entries
                        .values()
                        .filter(|alias| alias.owner == **version)
                        .all(|alias| {
                            alias.leases == 0
                                && alias.waiters == 0
                                && (!alias.retained || quarantined || self.stopping.is_cancelled())
                                && (!expired_only
                                    || now.duration_since(alias.idle_since)
                                        >= Duration::from_millis(self.limits.idle_ttl_ms))
                        })
            })
            .map(|(version, owner_entry)| {
                let idle = registry
                    .entries
                    .values()
                    .filter(|entry| entry.owner == *version)
                    .map(|entry| entry.idle_since)
                    .max()
                    .expect("owner exists");
                (
                    version.clone(),
                    owner_entry.state == RuntimeState::Quarantined,
                    idle,
                )
            })
            .collect();
        candidates.sort_by_key(|(_, quarantined, idle)| (*quarantined, *idle));
        if let Some(limit) = max_drains {
            candidates.truncate(limit);
        }
        let mut drains = Vec::with_capacity(candidates.len());
        for (version, _, _) in candidates {
            let entry = registry.entries.get(&version).expect("owner exists");
            let drain = IdleDrain {
                version: version.clone(),
                generation: entry.generation,
                resource: entry.resource.clone().expect("resource exists"),
            };
            for alias in registry
                .entries
                .values_mut()
                .filter(|entry| entry.owner == version)
            {
                alias.state = RuntimeState::Draining;
                alias.unload_running = true;
                alias.changed.send_replace(RuntimeState::Draining);
            }
            drains.push(drain);
        }
        drains
    }

    pub(in super::super) fn finish_drain(
        &self,
        version: &ProviderVersion,
        generation: u64,
        acknowledged: bool,
    ) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        let Some(entry) = registry.entries.get_mut(version) else {
            return;
        };
        if entry.generation != generation {
            return;
        }
        if !acknowledged {
            let now = Instant::now();
            for entry in registry
                .entries
                .values_mut()
                .filter(|entry| entry.owner == *version)
            {
                entry.unload_running = false;
                entry.idle_since = now;
            }
            registry.quarantine(version, "unload_failed");
            return;
        }
        let bytes = entry.bytes;
        let key = entry.resource_key.clone();
        if registry.evicted.len() >= self.limits.max_version_entries {
            registry.evicted.pop_front();
        }
        registry.evicted.push_back((key, version.clone()));
        registry.entries.retain(|_, entry| {
            if entry.owner == *version {
                entry.changed.send_replace(RuntimeState::Cold);
                false
            } else {
                true
            }
        });
        registry.reserved_bytes -= bytes;
        self.metrics
            .increment(super::super::RuntimeCounter::Eviction);
    }

    pub(in super::super) fn drain_timeout(&self, version: &ProviderVersion, generation: u64) {
        let mut registry = self.registry.lock().expect("runtime registry poisoned");
        // Aliases copy their owner's generation, so fencing on the owner covers them.
        let running = registry
            .entries
            .get(version)
            .is_some_and(|entry| entry.generation == generation && entry.unload_running);
        if running {
            registry.quarantine(version, "unload_timeout");
        }
    }

    /// Whether every remaining reservation belongs to a quarantined build nothing can unload.
    pub(in super::super) fn only_unreclaimable_reserved(&self) -> bool {
        let registry = self.registry.lock().expect("runtime registry poisoned");
        registry.reserved_bytes == registry.unreclaimable_bytes()
    }
}
