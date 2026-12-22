//! A `gateway:` ref is acquired through the runtime manager, which builds its runtime from the
//! `llm_gateway_models` row on first use. A model created after startup is therefore callable
//! without a restart, and a disabled one is refused.

use std::{sync::Arc, time::Duration};

use super::{ProviderDiagnosticLimiter, ProviderDiagnosticRequestError, ProviderDiagnosticService};
use crate::{
    config::DatabaseConfig,
    database::{Database, DesiredProvider},
    lifecycle::AdmissionGate,
    providers::{
        LlmError, LlmProvider, RuntimeCatalog,
        llm::{LlmEventStream, LlmOperation, LlmOutput, LlmRequest},
    },
    services::provider_runtime::{
        MemoryProfile, PreparedRuntime, ProviderRuntimeManager, RuntimeError, RuntimeLimits,
        RuntimeMaterializer, RuntimeResource, RuntimeState,
    },
    workers::{LlmRuntime, ProviderRuntimeAdmission},
};
use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};

struct ChatLlm;

#[async_trait::async_trait]
impl LlmProvider for ChatLlm {
    fn adapter(&self) -> &'static str {
        "gateway"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        Ok(Box::pin(futures_util::stream::empty()))
    }

    async fn execute_operation(&self, _: LlmOperation) -> Result<LlmOutput, LlmError> {
        Err(LlmError::Rejected)
    }
}

struct Resource(RuntimeCatalog);

impl RuntimeResource for Resource {
    fn unload(&self) -> bool {
        true
    }

    fn runtimes(&self) -> Option<RuntimeCatalog> {
        Some(self.0.clone())
    }
}

/// Builds each snapshot's runtime under the snapshot's own key, as the real loader does.
struct ChatMaterializer;

impl RuntimeMaterializer for ChatMaterializer {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<crate::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(crate::services::provider_runtime::RuntimePlan::isolated(
            MemoryProfile::configured(1),
            1,
        ))
    }

    fn build(
        &self,
        snapshot: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: ProviderRuntimeAdmission,
        _: Option<&dyn crate::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        let mut runtimes = RuntimeCatalog::default();
        runtimes.llm.insert(
            snapshot.key.clone(),
            Arc::new(LlmRuntime::new(
                Arc::new(ChatLlm),
                1,
                Duration::from_secs(60),
            )),
        );
        Ok(Arc::new(Resource(runtimes)))
    }
}

fn manager() -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 0,
            max_waiters: 8,
            max_resident_bytes: Some(8),
            max_resources: 8,
            max_version_entries: 16,
            admission_timeout_ms: 1_000,
            failure_cooldown_ms: 10,
            idle_ttl_ms: 60_000,
        },
        Arc::new(ChatMaterializer),
        AdmissionGate::open(),
        Arc::new(crate::services::provider::runtime::FixedMemoryProbe::large()),
    )
    .unwrap()
}

async fn test_database() -> Arc<Database> {
    Arc::new(
        Database::connect(&DatabaseConfig {
            url: "sqlite::memory:".into(),
            max_connections: 1,
            ..Default::default()
        })
        .await
        .unwrap(),
    )
}

#[tokio::test]
async fn a_gateway_model_created_after_startup_is_acquired_without_restart() {
    let database = test_database().await;
    // The service is built before the model exists, as it is at startup.
    let service = ProviderDiagnosticService::new(
        Arc::new(RuntimeCatalog::default()),
        None,
        Some(Arc::clone(&database)),
        ProviderDiagnosticLimiter::new(1),
        Duration::from_secs(5),
    )
    .with_runtime_manager(manager());
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings::new(
            ModelRef::parse("cc/claude-test").unwrap(),
            "Claude test".to_owned(),
        ))
        .await
        .unwrap();

    let acquired = service.managed_llm_provider("gateway:cc/claude-test").await;

    assert!(
        acquired.is_ok(),
        "a model created after startup is callable"
    );
    drop(acquired);

    let prepared = service.prepare("gateway:cc/claude-test").await.unwrap();
    assert_eq!(prepared.runtime.desired_state, RuntimeState::Ready);
}

#[tokio::test]
async fn a_disabled_gateway_model_is_refused_when_acquired() {
    let database = test_database().await;
    let service = ProviderDiagnosticService::new(
        Arc::new(RuntimeCatalog::default()),
        None,
        Some(Arc::clone(&database)),
        ProviderDiagnosticLimiter::new(1),
        Duration::from_secs(5),
    )
    .with_runtime_manager(manager());
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings {
            enabled: false,
            ..GatewayModelSettings::new(
                ModelRef::parse("cc/claude-off").unwrap(),
                "Claude off".to_owned(),
            )
        })
        .await
        .unwrap();

    let refused = service.managed_llm_provider("gateway:cc/claude-off").await;

    assert!(matches!(
        refused,
        Err(ProviderDiagnosticRequestError::Disabled)
    ));
}
