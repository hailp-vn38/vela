//! The LLM Gateway as the app wires it: the hub with its account pin source, and the build context
//! and metering the providers share.

use std::sync::Arc;

use super::startup::{
    ProviderHealthTarget, news_database_path, provider_health_observer_bridge,
};
use crate::{
    config::AppConfig,
    database::{
        Database,
        gateway_pins::StoredPins,
        secrets::SecretResolver,
    },
    providers::{ProviderBuildContext, llm::metered::MeteringDeps},
    services::llm_usage::LlmUsageLedger,
};
use llm_gateway::LlmGatewayHub;

pub(super) struct GatewayWiring {
    pub(super) usage_ledger: Arc<LlmUsageLedger>,
    pub(super) hub: Arc<LlmGatewayHub>,
    pub(super) build_context: ProviderBuildContext,
    pub(super) metering: MeteringDeps,
    pub(super) health_target: ProviderHealthTarget,
}

impl GatewayWiring {
    pub(super) async fn new(
        database: &Database,
        secret_resolver: &Arc<dyn SecretResolver>,
        config: &AppConfig,
    ) -> Self {
        let usage_ledger = Arc::new(LlmUsageLedger::new(database.clone()));
        let (health_target, health_observer) = provider_health_observer_bridge();
        let metering = MeteringDeps::with_observer(Arc::clone(&usage_ledger), health_observer);
        let hub = Arc::new(llm_gateway_hub(Some(database), secret_resolver, config));
        let _ = hub.reload_snapshot().await;
        let build_context = ProviderBuildContext::from_hub(&hub);
        Self {
            usage_ledger,
            hub,
            build_context,
            metering,
            health_target,
        }
    }
}

/// The gateway hub. With a database it reads the account pins that the stored refs hold, from the
/// database and the settings files.
pub(super) fn llm_gateway_hub(
    database: Option<&Database>,
    secret_resolver: &Arc<dyn SecretResolver>,
    config: &AppConfig,
) -> LlmGatewayHub {
    let hub = LlmGatewayHub::new(
        database.map(|database| database.pool().clone()),
        Arc::clone(secret_resolver),
    );
    match database {
        Some(database) => hub.with_pin_source(Arc::new(StoredPins::new(
            database.pool().clone(),
            config.orchestrator.store_dir.clone(),
            news_database_path(&config.database.url),
        ))),
        None => hub,
    }
}
