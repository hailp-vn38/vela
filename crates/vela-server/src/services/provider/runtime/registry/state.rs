//! Registry bookkeeping: which native resources exist and which provider versions use them.
use super::*;

/// Names one native resource for its whole life. Never reused, so it also fences completions and
/// releases that arrive after the resource was replaced.
pub(in super::super) type ResourceId = u64;

/// Every version points at exactly one resource and every resource has at least one version.
/// Versions whose plans carry the same key share a resource.
pub(super) struct Registry {
    pub(super) resources: HashMap<ResourceId, Resource>,
    pub(super) versions: HashMap<ProviderVersion, Version>,
    pub(super) evicted: std::collections::VecDeque<(Option<ResourceKey>, ProviderVersion)>,
    pub(super) next_id: ResourceId,
    pub(super) build_attempts: u64,
    // Capacities are process-wide configuration, so an identity or kind never changes width
    // across revisions; a mismatch is a configuration error rather than a resize.
    pub(super) quotas: HashMap<super::super::ProviderIdentity, (usize, ProviderRuntimeAdmission)>,
    pub(super) global_quotas: HashMap<String, (usize, ProviderRuntimeAdmission)>,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            resources: HashMap::new(),
            versions: HashMap::new(),
            evicted: Default::default(),
            next_id: 1,
            build_attempts: 0,
            quotas: HashMap::new(),
            global_quotas: HashMap::new(),
        }
    }
}
impl Registry {
    pub(super) fn resource_of(&self, version: &ProviderVersion) -> Option<&Resource> {
        let version = self.versions.get(version)?;
        self.resources.get(&version.resource)
    }
    pub(super) fn users(&self, id: ResourceId) -> impl Iterator<Item = &Version> {
        self.versions
            .values()
            .filter(move |version| version.resource == id)
    }
    /// Registers a build that is about to start, together with its first version.
    pub(super) fn insert_queued(
        &mut self,
        version: ProviderVersion,
        key: Option<ResourceKey>,
        bytes: u64,
        now: Instant,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        self.resources
            .insert(id, Resource::queued(version.clone(), key, bytes, now));
        self.attach(version, id, now);
    }
    pub(super) fn attach(&mut self, version: ProviderVersion, id: ResourceId, now: Instant) {
        self.versions.insert(
            version,
            Version {
                resource: id,
                leases: 0,
                waiters: 0,
                idle_since: now,
            },
        );
    }
    /// Waiters observe the closed state channel and admit their version again.
    pub(super) fn remove(&mut self, id: ResourceId) -> Option<Resource> {
        self.versions.retain(|_, version| version.resource != id);
        self.resources.remove(&id)
    }
    /// Forgets failed builds past their cooldown, and the quotas of identities no longer present.
    pub(super) fn expire(&mut self, now: Instant) {
        let expired: Vec<_> = self
            .resources
            .iter()
            .filter(|(id, resource)| {
                resource.state == RuntimeState::Failed
                    && now >= resource.retry_at
                    && self.users(**id).all(|version| version.waiters == 0)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.remove(id);
        }
        let identities: std::collections::HashSet<_> = self
            .versions
            .keys()
            .map(|version| version.identity.clone())
            .collect();
        self.quotas
            .retain(|identity, _| identities.contains(identity));
    }
    /// Refuses the resource to every version that uses it.
    pub(super) fn quarantine(&mut self, id: ResourceId, cause: &'static str) {
        if let Some(resource) = self.resources.get_mut(&id) {
            resource.quarantine(cause);
            resource.publish();
        }
    }
    /// Marks the resource as draining, so no acquisition joins before the unload ends.
    pub(super) fn begin_drain(&mut self, id: ResourceId) -> IdleDrain {
        let resource = self.resources.get_mut(&id).expect("drain candidate exists");
        resource.state = RuntimeState::Draining;
        resource.unload_running = true;
        resource.publish();
        IdleDrain {
            id,
            native: resource.native.clone().expect("drain candidate is built"),
        }
    }
    /// Conservative peak estimates of everything not yet acknowledged as unloaded.
    pub(super) fn reserved_bytes(&self) -> u64 {
        self.resources.values().map(|resource| resource.bytes).sum()
    }
    pub(super) fn bytes_in(&self, states: &[RuntimeState]) -> u64 {
        self.resources
            .values()
            .filter(|resource| states.contains(&resource.state))
            .map(|resource| resource.bytes)
            .sum()
    }
    /// Resources that hold a reservation; a failed build has returned its own.
    pub(super) fn reserved_resources(&self) -> usize {
        self.resources
            .values()
            .filter(|resource| resource.bytes > 0)
            .count()
    }
    /// Reservations held by quarantined builds that produced no resource. Nothing can unload
    /// them, so they stay accounted but no drain will ever return them. A resource whose unload
    /// failed or timed out may yet acknowledge, so it is not counted.
    pub(super) fn unreclaimable_bytes(&self) -> u64 {
        self.resources
            .values()
            .filter(|resource| {
                resource.state == RuntimeState::Quarantined && resource.native.is_none()
            })
            .map(|resource| resource.bytes)
            .sum()
    }
}

/// One native resource, from its queued build until its unload is acknowledged.
pub(super) struct Resource {
    /// The version whose acquisition started the build; it names the resource in logs.
    pub(super) built_for: ProviderVersion,
    pub(super) key: Option<ResourceKey>,
    pub(super) state: RuntimeState,
    pub(super) error: Option<RuntimeError>,
    changed: watch::Sender<RuntimeState>,
    pub(super) native: Option<Arc<dyn RuntimeResource>>,
    pub(super) physical_admission: Option<ProviderRuntimeAdmission>,
    pub(super) health_flags: Vec<Arc<std::sync::atomic::AtomicBool>>,
    pub(super) capabilities: Option<serde_json::Value>,
    pub(super) bytes: u64,
    pub(super) queued_at: Instant,
    pub(super) retry_at: Instant,
    pub(super) unload_running: bool,
    quarantine_logged: bool,
}
impl Resource {
    fn queued(
        built_for: ProviderVersion,
        key: Option<ResourceKey>,
        bytes: u64,
        now: Instant,
    ) -> Self {
        Self {
            built_for,
            key,
            state: RuntimeState::Queued,
            error: None,
            changed: watch::channel(RuntimeState::Queued).0,
            native: None,
            physical_admission: None,
            health_flags: Vec::new(),
            capabilities: None,
            bytes,
            queued_at: now,
            retry_at: now,
            unload_running: false,
            quarantine_logged: false,
        }
    }
    pub(super) fn healthy(&self) -> bool {
        self.health_flags
            .iter()
            .all(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    }
    pub(super) fn usable(&self) -> bool {
        self.state == RuntimeState::Ready && self.healthy()
    }
    /// Ready according to the registry, but its worker reported a failure since.
    pub(super) fn turned_unhealthy(&self) -> bool {
        self.state == RuntimeState::Ready && !self.healthy()
    }
    pub(super) fn subscribe(&self) -> watch::Receiver<RuntimeState> {
        self.changed.subscribe()
    }
    /// Wakes every waiter to look at the current state.
    pub(super) fn publish(&self) {
        self.changed.send_replace(self.state);
    }
    /// Quarantine refuses the resource until it acknowledges an unload, or for the process
    /// lifetime when the build left nothing to unload. It is logged once per resource with the
    /// provider and why, because unloads are retried; without it the operator sees only
    /// `provider_runtime_quarantined` at the session boundary.
    pub(super) fn quarantine(&mut self, cause: &'static str) {
        self.state = RuntimeState::Quarantined;
        self.error = Some(RuntimeError::Quarantined);
        if std::mem::replace(&mut self.quarantine_logged, true) {
            return;
        }
        tracing::warn!(
            subsystem = "provider.runtime",
            event = "provider_runtime_quarantined",
            provider = ?self.built_for.identity,
            revision = self.built_for.revision,
            cause,
            "provider runtime quarantined until it is unloaded"
        );
    }
}

/// Who is using a resource under one exact provider version.
pub(super) struct Version {
    pub(super) resource: ResourceId,
    pub(super) leases: usize,
    pub(super) waiters: usize,
    pub(super) idle_since: Instant,
}
impl Version {
    pub(super) fn unused(&self) -> bool {
        self.leases == 0 && self.waiters == 0
    }
}

pub(super) struct Waiter {
    pub(super) manager: Arc<ProviderRuntimeManager>,
    pub(super) version: ProviderVersion,
    pub(super) resource: ResourceId,
    pub(super) _capacity: OwnedSemaphorePermit,
}
impl Drop for Waiter {
    fn drop(&mut self) {
        let mut registry = self
            .manager
            .registry
            .lock()
            .expect("runtime registry poisoned");
        if let Some(version) = registry.versions.get_mut(&self.version)
            && version.resource == self.resource
        {
            version.waiters -= 1;
        }
    }
}

/// Capacity one native attempt holds until its terminal acknowledgement.
pub(super) struct AttemptPermits {
    pub(super) _attempt: OwnedSemaphorePermit,
    /// Claimed up front by speculation, otherwise when the build leaves the queue.
    pub(super) load: Option<OwnedSemaphorePermit>,
    /// Taken when the outcome is known, before it is published.
    pub(super) cold: Option<PilotPermit>,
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
    /// Real OS memory cannot hold the new runtime; `shortfall` more bytes must be free.
    OsMemoryShort {
        shortfall: u64,
    },
}

/// Identity rules shared by every acquisition path: database rows have positive ids and
/// revisions; deployment defaults and drafts use id 0 and exist only at revision 1.
pub(super) fn valid_snapshot(snapshot: &DesiredProvider) -> bool {
    bounded_snapshot(snapshot)
        && snapshot.id >= 0
        && snapshot.revision > 0
        && (snapshot.id != 0 || snapshot.revision == 1)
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
