//! The LLM Gateway as the app wires it: the hub with its account pin source, the build context
//! and metering the providers share, and the legacy gateway migration, which runs at startup and
//! again after a backup import.

use std::sync::Arc;

use super::startup::{
    BootstrapError, ProviderHealthTarget, news_database_path, provider_health_observer_bridge,
};
use crate::{
    config::AppConfig,
    database::{
        Database,
        backup::BackupImportOutcome,
        llm_gateway_migration::{
            MigrationReport, MigrationSources, StoredPins, migrate, rewrite_refs_in_json,
        },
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
/// database and the files the migration rewrites.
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

/// Moves the legacy gateway rows and their provider refs to the model catalog. It runs before any
/// provider is read, and a second run changes nothing.
pub(super) async fn migrate_llm_gateway(
    database: &Database,
    config: &AppConfig,
) -> Result<MigrationReport, BootstrapError> {
    let news_db = news_database_path(&config.database.url);
    let sources = MigrationSources {
        store_dir: &config.orchestrator.store_dir,
        news_db: news_db.as_deref(),
    };
    let report = migrate(database.pool(), &sources).await.map_err(|error| {
        tracing::error!(error = %error, "llm gateway migration failed");
        BootstrapError::StartupTask("llm_gateway_migration")
    })?;
    tracing::info!(
        models_created = report.models_created,
        models_existing = report.models_existing,
        changes = report.changes,
        skipped = report.skipped.len(),
        "llm gateway migration finished"
    );
    Ok(report)
}

/// A backup can carry legacy gateway rows and refs. Moves them the same way startup does, and
/// moves the companion settings of the backup with the same refs. A failed run is reported as an
/// import warning, and the next startup runs the migration again.
pub(super) async fn migrate_after_backup_import(
    database: Option<&Database>,
    config: &AppConfig,
    outcome: &mut BackupImportOutcome,
) {
    let Some(database) = database else {
        return;
    };
    let ref_map = match migrate_llm_gateway(database, config).await {
        Ok(report) => report.ref_map,
        Err(_) => {
            outcome
                .report
                .warnings
                .push("The LLM gateway migration failed after the import; it runs again at the next startup.".to_owned());
            return;
        }
    };
    if let Some(background) = outcome.companion_settings.background_settings.as_mut() {
        rewrite_refs_in_json(background, &ref_map);
    }
}
