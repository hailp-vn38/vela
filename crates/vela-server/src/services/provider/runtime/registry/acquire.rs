//! Public acquisition entry points and the shared admission retry loop.
use super::*;

impl ProviderRuntimeManager {
    pub async fn acquire(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
    ) -> Result<ResourceLease, RuntimeError> {
        let deadline = Instant::now() + Duration::from_millis(self.limits.admission_timeout_ms);
        self.acquire_until(snapshot, deadline).await
    }

    /// Caller stages share this overall deadline. The native attempt outlives cancelled waiters.
    pub async fn acquire_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id == 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion::database(snapshot.id, snapshot.revision);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    /// Acquires the runtime of a `llm_gateway_models` row. The snapshot is built from the row, and
    /// its revision is a fingerprint of the row's settings, so an edit gets a fresh runtime.
    pub async fn acquire_gateway_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id <= 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion::gateway(snapshot.key.clone(), snapshot.revision);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    pub async fn acquire_deployment_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) || snapshot.id != 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = deployment_version(&snapshot);
        self.acquire_admitted(snapshot, version, deadline, Admission::explicit())
            .await
    }

    pub async fn acquire_draft_until(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        secrets: Arc<dyn crate::database::secrets::SecretResolver>,
        deadline: Instant,
    ) -> Result<ResourceLease, RuntimeError> {
        // Drafts carry the deployment-shaped identity (id 0, revision 1) until saved.
        if !valid_snapshot(&snapshot) || snapshot.id != 0 {
            return Err(RuntimeError::Configuration);
        }
        let version = ProviderVersion {
            identity: super::super::ProviderIdentity::Draft(uuid::Uuid::new_v4()),
            revision: 1,
        };
        let admission = Admission {
            draft_secrets: Some(secrets),
            ..Admission::explicit()
        };
        self.acquire_admitted(snapshot, version, deadline, admission)
            .await
    }

    /// One exact-version acquisition under a shared deadline. Memory pressure evicts one LRU
    /// idle resource per round; a version unloaded while this caller waited is admitted again
    /// instead of failing, since the eviction raced an acquisition it could not see.
    pub(super) async fn acquire_admitted(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
        version: ProviderVersion,
        deadline: Instant,
        mut admission: Admission,
    ) -> Result<ResourceLease, RuntimeError> {
        let mut last_error = RuntimeError::MemoryPressure;
        // Each pressure round evicts one of at most max_resources resources; the extra rounds
        // allow a re-admission after a drain. The shared deadline bounds every pass regardless.
        for _ in 0..=self.limits.max_resources + 1 {
            match self
                .acquire_version_until(
                    snapshot.clone(),
                    version.clone(),
                    deadline,
                    admission.preclaimed_load.take(),
                    admission.draft_secrets.clone(),
                )
                .await
            {
                Ok(Joined::Lease(lease)) => return Ok(lease),
                // Speculation owns no loader slot after its first pass and must never queue.
                Ok(Joined::OsMemoryShort) => return Err(RuntimeError::MemoryPressure),
                Ok(Joined::Readmit) if admission.speculative => return Err(RuntimeError::Busy),
                Ok(Joined::Readmit) => last_error = RuntimeError::Unavailable,
                Err(RuntimeError::MemoryPressure) if admission.evict_on_pressure => {
                    if self.evict_pressure_until(deadline).await? == 0 {
                        return Err(RuntimeError::MemoryPressure);
                    }
                    last_error = RuntimeError::MemoryPressure;
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error)
    }

    pub(crate) fn prewarm_capacity(&self) -> usize {
        self.limits.max_pending_loads
    }
    pub(crate) fn prewarm_resource_key(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<Option<super::super::ResourceKey>, RuntimeError> {
        self.builder.resource_key(snapshot)
    }
    pub(crate) fn stopping_token(&self) -> CancellationToken {
        self.stopping.clone()
    }
    /// Speculation never queues for admission: explicit FIFO waiters are served first. Only the
    /// build of a fingerprint with nothing learned may still wait for every loader slot (M8).
    pub(crate) async fn acquire_speculative(
        self: &Arc<Self>,
        snapshot: DesiredProvider,
    ) -> Result<ResourceLease, RuntimeError> {
        if !valid_snapshot(&snapshot) {
            return Err(RuntimeError::Configuration);
        }
        if self.accounting().waiters > 0 {
            return Err(RuntimeError::Busy);
        }
        let load = self
            .loads
            .clone()
            .try_acquire_owned()
            .map_err(|_| RuntimeError::Busy)?;
        let version = if snapshot.id == 0 {
            deployment_version(&snapshot)
        } else {
            ProviderVersion::database(snapshot.id, snapshot.revision)
        };
        let admission = Admission {
            preclaimed_load: Some(load),
            draft_secrets: None,
            evict_on_pressure: false,
            speculative: true,
        };
        self.acquire_admitted(snapshot, version, self.admission_deadline(), admission)
            .await
    }
}
