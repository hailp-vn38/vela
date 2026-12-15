//! Admission and lifecycle ownership for bounded provider diagnostics.
//!
//! HTTP handlers deliberately do not own these permits: a request timeout only asks a worker to
//! stop. The lease remains alive until a terminal acknowledgement or an explicit quarantine.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[cfg(test)]
use crate::providers::ProviderType;
use ::llm_gateway::{GatewayModels, ModelRef};
use crate::{
    database::{Database, DesiredProvider},
    providers::{DatabaseRuntimeSnapshot, DatabaseRuntimeStatus, RuntimeCatalog},
    services::provider::SnapshotError,
    services::provider_runtime::{ProviderRuntimeManager, ResourceLease, RuntimeError},
    workers::ProviderCapacityPermit,
};

mod execution;
mod runners;
mod speaker;
mod types;

pub use types::*;

/// The application-owned diagnostic admission boundary. It never constructs or reloads a runtime.
pub struct ProviderDiagnosticService {
    limiter: ProviderDiagnosticLimiter,
    pilot: Option<crate::session::pilot::PilotAdmission>,
    execution_timeout: Duration,
    registry: Arc<RuntimeCatalog>,
    runtime_snapshot: Option<Arc<DatabaseRuntimeSnapshot>>,
    database: Option<Arc<Database>>,
    /// Quarantined permits intentionally stay owned until process teardown. This makes degraded
    /// capacity observable by admission rather than accidentally reusing a worker that has not
    /// acknowledged cancellation.
    quarantined_capacity: Arc<Mutex<Vec<QuarantinedDiagnosticCapacity>>>,
    manager: Option<Arc<ProviderRuntimeManager>>,
    config: Option<Arc<crate::config::AppConfig>>,
    managed_target: Option<DesiredProvider>,
    managed_admission: Mutex<Option<ProviderDiagnosticPermit>>,
    _managed_lease: Option<ResourceLease>,
}

struct QuarantinedDiagnosticCapacity {
    _pipeline: Option<crate::session::pilot::PilotPermit>,
    _capacity: ProviderCapacityPermit,
    _resource: Option<ResourceLease>,
}

pub struct ProviderDiagnosticLease {
    pipeline: Option<crate::session::pilot::PilotPermit>,
    _diagnostic: ProviderDiagnosticPermit,
    capacity: Option<ProviderCapacityPermit>,
    quarantine: Arc<Mutex<Vec<QuarantinedDiagnosticCapacity>>>,
    resource_lease: Option<ResourceLease>,
    pub metadata: ProviderDiagnosticRuntimeMetadata,
}

impl ProviderDiagnosticService {
    pub fn new(
        registry: Arc<RuntimeCatalog>,
        runtime_snapshot: Option<Arc<DatabaseRuntimeSnapshot>>,
        database: Option<Arc<Database>>,
        limiter: ProviderDiagnosticLimiter,
        execution_timeout: Duration,
    ) -> Self {
        assert!(!execution_timeout.is_zero());
        Self {
            limiter,
            pilot: None,
            execution_timeout,
            registry,
            runtime_snapshot,
            database,
            quarantined_capacity: Arc::new(Mutex::new(Vec::new())),
            manager: None,
            config: None,
            managed_target: None,
            managed_admission: Mutex::new(None),
            _managed_lease: None,
        }
    }

    pub fn with_pilot_admission(mut self, pilot: crate::session::pilot::PilotAdmission) -> Self {
        self.pilot = Some(pilot);
        self
    }

    pub fn with_runtime_manager(mut self, manager: Arc<ProviderRuntimeManager>) -> Self {
        self.manager = Some(manager);
        self
    }

    pub fn with_config(mut self, config: Arc<crate::config::AppConfig>) -> Self {
        self.config = Some(config);
        self
    }

    /// The snapshot of a `gateway:<model ref>` ref, built from its `llm_gateway_models` row. A
    /// pinned ref (`@account`) is not a catalog model and a disabled row is refused.
    async fn gateway_snapshot(
        &self,
        key: &str,
    ) -> Result<DesiredProvider, ProviderDiagnosticRequestError> {
        let database = self
            .database
            .as_ref()
            .ok_or(ProviderDiagnosticRequestError::DatabaseUnavailable)?;
        let model = key
            .strip_prefix("gateway:")
            .and_then(|raw| ModelRef::parse(raw).ok())
            .filter(|model| model.account().is_none())
            .ok_or(ProviderDiagnosticRequestError::NotFound)?;
        let row = GatewayModels::new(Some(database.pool().clone()))
            .get(&model)
            .await
            .map_err(|_| ProviderDiagnosticRequestError::DatabaseUnavailable)?
            .ok_or(ProviderDiagnosticRequestError::NotFound)?;
        if !row.settings.enabled {
            return Err(ProviderDiagnosticRequestError::Disabled);
        }
        Ok(crate::providers::gateway_model::gateway_model_snapshot(&row))
    }

    async fn request_snapshot(
        &self,
        key: &str,
        kind: &str,
    ) -> Result<DesiredProvider, ProviderDiagnosticRequestError> {
        if let Some(snapshot) = &self.managed_target {
            return Ok(snapshot.clone());
        }
        let reference = crate::providers::config_catalog::ProviderRef::parse(
            key,
            (!kind.is_empty()).then_some(kind),
        )
        .map_err(|_| ProviderDiagnosticRequestError::TypeMismatch)?;
        if reference.origin == crate::providers::config_catalog::ProviderOrigin::Config {
            if self.manager.is_none() {
                return Err(ProviderDiagnosticRequestError::ConfigManagerRequired);
            }
            return reference
                .snapshot(self.config.as_deref().ok_or(RuntimeError::Configuration)?)
                .map_err(|_| ProviderDiagnosticRequestError::NotFound);
        }
        let database = self
            .database
            .as_ref()
            .ok_or(ProviderDiagnosticRequestError::DatabaseUnavailable)?;
        crate::services::provider::desired_provider_by_key(
            database,
            key,
            (!kind.is_empty()).then_some(kind),
        )
        .await
        .map_err(|error| match error {
            SnapshotError::NotFound => ProviderDiagnosticRequestError::NotFound,
            SnapshotError::Disabled => ProviderDiagnosticRequestError::Disabled,
            SnapshotError::WrongKind => ProviderDiagnosticRequestError::TypeMismatch,
            SnapshotError::Configuration => {
                ProviderDiagnosticRequestError::Runtime(RuntimeError::Configuration)
            }
            SnapshotError::Database => ProviderDiagnosticRequestError::DatabaseUnavailable,
        })
    }

    async fn managed_request(
        &self,
        key: &str,
        kind: &str,
    ) -> Result<Self, ProviderDiagnosticRequestError> {
        let reference = crate::providers::config_catalog::ProviderRef::parse(key, Some(kind))
            .map_err(|_| ProviderDiagnosticRequestError::TypeMismatch)?;
        let snapshot = match reference.origin {
            crate::providers::config_catalog::ProviderOrigin::Gateway => {
                self.gateway_snapshot(key).await?
            }
            _ => self.request_snapshot(key, kind).await?,
        };
        let admission = self.limiter.try_acquire()?;
        let manager = self.manager.as_ref().expect("managed path checked");
        let test_deadline = tokio::time::Instant::now() + self.execution_timeout;
        let deadline = manager.admission_deadline().min(test_deadline);
        let lease = match reference.origin {
            crate::providers::config_catalog::ProviderOrigin::Config => {
                manager
                    .acquire_deployment_until(snapshot.clone(), deadline)
                    .await?
            }
            crate::providers::config_catalog::ProviderOrigin::Database => {
                manager.acquire_until(snapshot.clone(), deadline).await?
            }
            // The runtime is built from the catalog row on first use, so a model added after
            // startup needs no restart.
            crate::providers::config_catalog::ProviderOrigin::Gateway => {
                manager
                    .acquire_gateway_until(snapshot.clone(), deadline)
                    .await?
            }
        };
        let registry = lease.runtimes().ok_or(RuntimeError::Unavailable)?;
        let runtime_snapshot = DatabaseRuntimeSnapshot::from_states([(
            snapshot.key.clone(),
            crate::providers::DatabaseRuntimeState {
                provider_id: snapshot.id,
                desired_revision: snapshot.revision,
                status: DatabaseRuntimeStatus::Loaded,
                failure: None,
            },
        )]);
        Ok(Self {
            limiter: self.limiter.clone(),
            pilot: self.pilot.clone(),
            execution_timeout: test_deadline.saturating_duration_since(tokio::time::Instant::now()),
            registry: Arc::new(registry),
            runtime_snapshot: Some(Arc::new(runtime_snapshot)),
            database: self.database.clone(),
            quarantined_capacity: Arc::clone(&self.quarantined_capacity),
            manager: None,
            config: None,
            managed_target: Some(snapshot),
            managed_admission: Mutex::new(Some(admission)),
            _managed_lease: Some(lease),
        })
    }

    pub(crate) async fn draft_request(
        &self,
        snapshot: DesiredProvider,
        secrets: Arc<dyn crate::database::secrets::SecretResolver>,
    ) -> Result<Self, ProviderDiagnosticRequestError> {
        let admission = self.limiter.try_acquire()?;
        let manager = self
            .manager
            .as_ref()
            .ok_or(ProviderDiagnosticError::Unavailable)?;
        let test_deadline = tokio::time::Instant::now() + self.execution_timeout;
        let deadline = manager.admission_deadline().min(test_deadline);
        let lease = manager
            .acquire_draft_until(snapshot.clone(), secrets, deadline)
            .await?;
        let registry = lease.runtimes().ok_or(RuntimeError::Unavailable)?;
        Ok(Self {
            limiter: self.limiter.clone(),
            pilot: self.pilot.clone(),
            execution_timeout: test_deadline.saturating_duration_since(tokio::time::Instant::now()),
            registry: Arc::new(registry),
            runtime_snapshot: None,
            database: None,
            quarantined_capacity: self.quarantined_capacity.clone(),
            manager: None,
            config: None,
            managed_target: Some(snapshot),
            managed_admission: Mutex::new(Some(admission)),
            _managed_lease: Some(lease),
        })
    }

    /// Idempotent explicit preparation. A short response wait never cancels the manager's
    /// accepted native attempt. The exact snapshot is retained by that bounded attempt.
    pub async fn prepare(
        &self,
        key: &str,
    ) -> Result<ProviderPrepareResult, ProviderDiagnosticRequestError> {
        let manager = self
            .manager
            .as_ref()
            .ok_or(ProviderDiagnosticError::RuntimeNotLoaded)?;
        let snapshot = self.request_snapshot(key, "").await?;
        let _admission = self.limiter.try_acquire()?;
        let deadline = manager
            .admission_deadline()
            .min(tokio::time::Instant::now() + Duration::from_millis(25));
        let result = manager.acquire_until(snapshot.clone(), deadline).await;
        let runtime = manager.inspect(snapshot.id, snapshot.revision);
        match result {
            Ok(lease) => drop(lease),
            Err(RuntimeError::Timeout)
                if matches!(
                    runtime.desired_state,
                    crate::services::provider_runtime::RuntimeState::Queued
                        | crate::services::provider_runtime::RuntimeState::Loading
                        | crate::services::provider_runtime::RuntimeState::Ready
                ) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(ProviderPrepareResult {
            provider_key: snapshot.key,
            desired_revision: snapshot.revision,
            runtime,
        })
    }

    /// Shared execution bound used by every provider-specific diagnostic runner.
    pub fn execution_timeout(&self) -> Duration {
        self.execution_timeout
    }
}

#[cfg(test)]
mod gateway_tests;
#[cfg(test)]
mod tests;
