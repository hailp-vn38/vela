//! Registry bookkeeping types and snapshot validation helpers.
use super::*;

/// Quarantine is sticky for the process lifetime and refuses every later admission of the
/// version, so each transition is logged once with the provider and why; without it the operator
/// sees only `provider_runtime_quarantined` at the session boundary.
pub(super) fn log_quarantine(version: &ProviderVersion, cause: &'static str) {
    tracing::warn!(
        subsystem = "provider.runtime",
        event = "provider_runtime_quarantined",
        provider = ?version.identity,
        revision = version.revision,
        cause,
        "provider runtime quarantined until process restart"
    );
}

pub(super) struct Registry {
    pub(super) entries: HashMap<ProviderVersion, Entry>,
    pub(super) evicted:
        std::collections::VecDeque<(Option<super::super::ResourceKey>, ProviderVersion)>,
    /// Deployment versions retained for the process lifetime. Kept apart from entries so a
    /// default that was drained after quarantine is retained again once it is rebuilt.
    pub(super) retained_deployments: std::collections::HashSet<ProviderVersion>,
    pub(super) next_generation: u64,
    pub(super) reserved_bytes: u64,
    pub(super) build_attempts: u64,
    // Capacities are process-wide configuration, so an identity or kind never changes width
    // across revisions; a mismatch is a configuration error rather than a resize.
    pub(super) quotas: HashMap<super::super::ProviderIdentity, (usize, ProviderRuntimeAdmission)>,
    pub(super) global_quotas: HashMap<String, (usize, ProviderRuntimeAdmission)>,
}
impl Registry {
    /// Quarantine a backing resource as one unit: its owner and every alias sharing it.
    pub(super) fn quarantine(&mut self, owner: &ProviderVersion, cause: &'static str) {
        // A quarantined resource is drained again (and on shutdown, repeatedly); only the
        // transition is worth a log line.
        if self
            .entries
            .get(owner)
            .is_some_and(|entry| entry.state != RuntimeState::Quarantined)
        {
            log_quarantine(owner, cause);
        }
        for entry in self
            .entries
            .values_mut()
            .filter(|entry| entry.owner == *owner)
        {
            entry.state = RuntimeState::Quarantined;
            entry.error = Some(RuntimeError::Quarantined);
            entry.changed.send_replace(RuntimeState::Quarantined);
        }
    }
    /// Reservations held by quarantined builds that produced no resource. Nothing can unload
    /// them, so they stay accounted but no drain will ever return them. A resource whose unload
    /// failed or timed out still holds a resource and may yet acknowledge, so it is not counted.
    pub(super) fn unreclaimable_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter(|(version, entry)| {
                **version == entry.owner
                    && entry.state == RuntimeState::Quarantined
                    && entry.resource.is_none()
            })
            .map(|(_, entry)| entry.bytes)
            .sum()
    }
}
pub(super) struct Entry {
    pub(super) owner: ProviderVersion,
    pub(super) resource_key: Option<super::super::ResourceKey>,
    pub(super) retained: bool,
    pub(super) physical_admission: Option<ProviderRuntimeAdmission>,
    pub(super) health_flags: Vec<Arc<std::sync::atomic::AtomicBool>>,
    pub(super) capabilities: Option<serde_json::Value>,
    pub(super) generation: u64,
    pub(super) state: RuntimeState,
    pub(super) changed: watch::Sender<RuntimeState>,
    pub(super) resource: Option<Arc<dyn RuntimeResource>>,
    pub(super) error: Option<RuntimeError>,
    pub(super) bytes: u64,
    pub(super) leases: usize,
    pub(super) waiters: usize,
    pub(super) idle_since: Instant,
    pub(super) retry_at: Instant,
    pub(super) unload_running: bool,
}
impl Entry {
    pub(super) fn alias(&self) -> Self {
        let (changed, _) = watch::channel(self.state);
        Self {
            owner: self.owner.clone(),
            resource_key: self.resource_key.clone(),
            retained: false,
            physical_admission: self.physical_admission.clone(),
            health_flags: self.health_flags.clone(),
            capabilities: self.capabilities.clone(),
            generation: self.generation,
            state: self.state,
            changed,
            resource: self.resource.clone(),
            error: self.error,
            bytes: 0,
            leases: 0,
            waiters: 0,
            idle_since: Instant::now(),
            retry_at: self.retry_at,
            unload_running: self.unload_running,
        }
    }
    pub(super) fn healthy(&self) -> bool {
        self.health_flags
            .iter()
            .all(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    }
}
pub(super) struct Waiter {
    pub(super) manager: Arc<ProviderRuntimeManager>,
    pub(super) version: ProviderVersion,
    pub(super) generation: u64,
    pub(super) _capacity: OwnedSemaphorePermit,
}
impl Drop for Waiter {
    fn drop(&mut self) {
        let mut registry = self
            .manager
            .registry
            .lock()
            .expect("runtime registry poisoned");
        if let Some(entry) = registry.entries.get_mut(&self.version)
            && entry.generation == self.generation
        {
            entry.waiters -= 1;
        }
    }
}

/// What a build needs to turn its RSS growth into a learned estimate.
pub(super) struct Measure {
    pub(super) fingerprint: String,
    /// Nothing is learned for this fingerprint yet, so the build runs without other builds.
    pub(super) solo: bool,
    /// Bytes the entry reserved at admission.
    pub(super) reserved: u64,
}

/// How one acquisition is admitted. Explicit callers evict under memory pressure; speculative
/// prewarm brings its own loader slot and gives up instead of evicting.
pub(super) struct Admission {
    pub(super) preclaimed_load: Option<OwnedSemaphorePermit>,
    pub(super) draft_secrets: Option<Arc<dyn crate::database::secrets::SecretResolver>>,
    pub(super) evict_on_pressure: bool,
    pub(super) speculative: bool,
}
impl Admission {
    pub(super) fn explicit() -> Self {
        Self {
            preclaimed_load: None,
            draft_secrets: None,
            evict_on_pressure: true,
            speculative: false,
        }
    }
}

/// Outcome of joining one entry: a lease, or a request to admit the version again because the
/// joined entry was unloaded or replaced while this caller waited.
pub(super) enum Joined {
    Lease(ResourceLease),
    Readmit,
    /// Real OS memory cannot hold the new runtime; evicting bookkeeping entries would not help.
    OsMemoryShort,
}

/// Identity rules shared by every acquisition path: database rows have positive ids and
/// revisions; deployment defaults and drafts use id 0 and exist only at revision 1.
pub(super) fn valid_snapshot(snapshot: &DesiredProvider) -> bool {
    bounded_snapshot(snapshot)
        && snapshot.id >= 0
        && snapshot.revision > 0
        && (snapshot.id != 0 || snapshot.revision == 1)
}

pub(super) fn deployment_version(snapshot: &DesiredProvider) -> ProviderVersion {
    ProviderVersion {
        identity: super::super::ProviderIdentity::Deployment {
            kind: snapshot.kind.clone(),
            key: snapshot.key.clone(),
        },
        revision: snapshot.revision,
    }
}

pub(super) fn bounded_snapshot(snapshot: &DesiredProvider) -> bool {
    !snapshot.key.is_empty()
        && snapshot.key.len() <= 128
        && snapshot.kind.len() <= 16
        && snapshot.adapter.len() <= 64
        && snapshot.config_json.len() <= 65_536
        && snapshot
            .secret_ref
            .as_ref()
            .is_none_or(|value| crate::database::secrets::SecretRef::parse(value.clone()).is_ok())
}
