//! Process startup: the one ordered sequence that turns an [`AppConfig`] into a serving router.
//!
//! Every caller — the production binary, tests that inject providers, deployments that own secret
//! resolution — goes through [`Startup::run`]. The only thing that varies between them is where
//! provider runtimes come from ([`ProviderSource`]); the validation, database, service preparation
//! and background-task steps around it are written once here.

use super::{
    AppState, GatewayRuntimeDependencies, admin, router_with_wired_state, state, wiki_sync,
};
use crate::{
    config::{AppConfig, ConfigError},
    database::{
        Database, DatabaseError, DesiredProvider, ProviderLoadPlan,
        secrets::{EnvSecretResolver, SecretResolver},
    },
    lifecycle::RuntimeLifecycle,
    providers::{
        DatabaseMaterialization, LoadedProviders, ProviderBuildContext, ProviderSet,
        RequiredProviderUnavailable, materialize_database_providers_with_context_and_metering,
    },
};
use axum::Router;
use browser::{self, BrowserRuntimeConfig};
use sqlx::sqlite::SqliteConnectOptions;
use std::{
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use tracing::{info, warn};

/// Why startup refused to produce a router. Each variant names the step that failed, so an
/// operator can tell a bad config from a missing model from an unreachable dependency.
#[derive(Debug, Error)]
pub enum BootstrapError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    TaskFlow(#[from] crate::services::task_flow::TaskFlowError),
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error("provider_startup_failed: {0}")]
    Provider(ProviderStartupFailure),
    #[error("worker_runtime_startup_failed: {0}")]
    WorkerRuntime(String),
    #[error("provider_models_startup_failed: {0}")]
    ProviderModels(#[from] crate::providers::assets::ModelPreparationError),
    #[error("startup_task_failed: {0}")]
    StartupTask(&'static str),
    #[error("enrollment_prompt_startup_failed: prepare 24kHz mono PCM16 WAV assets")]
    Enrollment,
    #[error("device_push_startup_failed: {0}")]
    DevicePush(String),
    #[error("admin_auth_startup_failed")]
    AdminAuth(#[source] sqlx::Error),
    #[error(transparent)]
    News(#[from] news::NewsError),
}

/// Which provider step failed. Carries identifiers only: provider errors can embed resolved
/// credentials, so their text never reaches this type.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProviderStartupFailure {
    #[error("local providers could not be loaded")]
    LocalLoad,
    #[error("required database provider `{provider_key}` is unavailable")]
    RequiredUnavailable { provider_key: String },
    #[error("provider runtime manager could not be built")]
    RuntimeManager,
    #[error("startup provider {kind}/{key} could not be made resident")]
    StartupProvider { kind: String, key: String },
    #[error("prewarm template selection could not be read")]
    PrewarmSelection,
}

impl From<ProviderStartupFailure> for BootstrapError {
    fn from(failure: ProviderStartupFailure) -> Self {
        Self::Provider(failure)
    }
}

/// Where startup gets provider runtimes. This is the startup seam: everything else is shared.
enum ProviderSource {
    /// The deployment's own providers: model files are installed first, then runtimes are built
    /// locally or, with `[provider_runtime]`, by the managed runtime.
    Deployment,
    /// Providers the caller already built. Nothing is downloaded or loaded from disk.
    Injected(Arc<ProviderSet>),
}

/// Builds the application. Defaults: deployment providers, environment secrets and a lifecycle
/// derived from the config's shutdown grace.
///
/// Order is fixed and is the interface's main promise: config validation (no side effects; for
/// deployment providers) →
/// database open and migrate → interrupted wiki conversations recovered → providers → services →
/// background tasks → router. Any failure happens before a listener could bind.
pub struct Startup {
    config: AppConfig,
    lifecycle: Option<Arc<RuntimeLifecycle>>,
    secret_resolver: Arc<dyn SecretResolver>,
    providers: ProviderSource,
}

impl Startup {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config,
            lifecycle: None,
            secret_resolver: Arc::new(EnvSecretResolver),
            providers: ProviderSource::Deployment,
        }
    }

    /// Use a lifecycle the caller owns, so the process owner drives the same ordered shutdown the
    /// router's components see (admission gate, drain registry, External MCP limiter).
    pub fn with_lifecycle(mut self, lifecycle: Arc<RuntimeLifecycle>) -> Self {
        self.lifecycle = Some(lifecycle);
        self
    }

    /// Resolve database provider credentials through this resolver instead of the environment.
    pub fn with_secret_resolver(mut self, secret_resolver: Arc<dyn SecretResolver>) -> Self {
        self.secret_resolver = secret_resolver;
        self
    }

    /// Use already-built providers. They stand in for the config's provider section, so config
    /// validation, model preparation and the builtin speaker are skipped.
    pub fn with_providers(mut self, providers: Arc<ProviderSet>) -> Self {
        self.providers = ProviderSource::Injected(providers);
        self
    }

    pub async fn run(self) -> Result<Router, BootstrapError> {
        let Self {
            config,
            lifecycle,
            secret_resolver,
            providers,
        } = self;
        // The injected set replaces the config's provider declarations (defaults point at it), so
        // only a deployment config is a complete, checkable description of what will load.
        if matches!(providers, ProviderSource::Deployment) {
            config.validate()?;
        } else {
            config
                .browser
                .validate()
                .map_err(|error| BootstrapError::Config(ConfigError::Validation(error)))?;
        }
        crate::services::crawl::flow::validate_builtin_flows()
            .map_err(|_| BootstrapError::StartupTask("crawl_flow_builtin"))?;
        let lifecycle = lifecycle.unwrap_or_else(|| RuntimeLifecycle::from_config(&config));
        let browser_runtime = BrowserRuntimeConfig::from_browser_config(&config.browser)
            .map_err(BootstrapError::WorkerRuntime)?;
        let browser_control = browser::init_with_control(browser_runtime);
        if config.browser.crawl.is_some()
            || config.browser.trusted.is_some()
            || config.browser.site_auth.is_some()
        {
            lifecycle.observe_browser_runtime(&browser_control);
        }
        let database = Database::connect(&config.database).await?;
        migrate_llm_gateway(&database, &config).await?;
        recover_wiki_conversations(&database).await?;
        let mut state = match providers {
            ProviderSource::Injected(providers) => {
                materialized_state(
                    config,
                    database,
                    secret_resolver,
                    lifecycle,
                    Some(providers),
                )
                .await?
            }
            ProviderSource::Deployment => {
                prepare_declared_assets(&config).await?;
                let mut state = if config.provider_runtime.is_some() {
                    managed_state(config, database, secret_resolver, lifecycle).await?
                } else {
                    materialized_state(config, database, secret_resolver, lifecycle, None).await?
                };
                prepare_builtin_speaker(&mut state).await;
                state
            }
        };
        prepare_services(&mut state).await?;
        prepare_news(&mut state)?;
        super::wire_services(&mut state);
        // Recovery only touches the database; the crawl service (and its wiki) opens on first use.
        if let Some(database) = state.database.as_deref()
            && crate::database::crawl::CrawlFlowRepository::new(database)
                .recover_interrupted()
                .await
                .is_err()
        {
            tracing::warn!(
                event = "crawl_run_recovery_failed",
                "Crawl runs could not be recovered during startup"
            );
        }
        start_background(&state);
        Ok(router_with_wired_state(state))
    }
}

/// Startup with injected providers and every other default. The common test entry point.
pub async fn bootstrap_with_providers(
    config: AppConfig,
    providers: Arc<ProviderSet>,
) -> Result<Router, BootstrapError> {
    Startup::new(config).with_providers(providers).run().await
}

/// Starts every long-lived task the application owns. Idempotent per `AppState`: clones share the
/// flag, so a second call is a no-op. Building a router never starts anything; only this does.
pub fn start_background(state: &AppState) {
    if state
        .background_started
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        return;
    }
    state
        .system_metrics
        .clone()
        .start(state.lifecycle.listening().clone());
    // The stream outlives `listening` until `stopping`, so the snapshot keeps publishing the
    // shutting-down readiness and draining session count while Admins still watch.
    state
        .system_live()
        .start(state.lifecycle.stopping().clone());
    start_provider_health_scheduler(state);
    if let Some(ref hub) = state.notification_hub {
        hub.start_workers(state.lifecycle.stopping().clone());
    }
    if let Some(news) = state.news.clone() {
        tokio::spawn(news.run_schedule(state.lifecycle.stopping().clone()));
    }
    if let Some(crawl_service) = state.get_or_init_crawl_service() {
        crate::services::crawl::scheduler::start(crawl_service, state.lifecycle.stopping().clone());
    }
    if state.database.is_some() {
        let _refresh_loop = state.llm_gateway_hub.spawn_proactive_refresh_loop(
            Duration::from_secs(60),
            300,
            state.lifecycle.stopping().clone(),
        );
    }
    if let Some(database) = state.database.clone() {
        crate::services::reminder_scheduler::start_with_wake(
            crate::database::notifications::DeviceNotifications::new((*database).clone()),
            state.active_device_sessions.clone(),
            state.notification_hub.clone(),
            state.device_push.clone(),
            state.lifecycle.stopping().clone(),
        );
    }
    wiki_sync::start_if_enabled(state);
}

fn prepare_news(state: &mut AppState) -> Result<(), BootstrapError> {
    let Some(db_path) = news_database_path(&state.config.database.url) else {
        return Ok(());
    };
    let pages = Arc::new(crate::services::news::page_source::NewsPageSource::new(
        browser::shared(),
    ));
    let llm = configured_news_llm(state);
    state.news = Some(news::News::open(
        news::NewsConfig::new(db_path),
        news::Ports { pages, llm },
    )?);
    Ok(())
}

/// Moves the legacy gateway rows and their provider refs to the model catalog. It runs before any
/// provider is read, and a second run changes nothing.
pub(super) async fn migrate_llm_gateway(
    database: &Database,
    config: &AppConfig,
) -> Result<crate::database::llm_gateway_migration::MigrationReport, BootstrapError> {
    let news_db = news_database_path(&config.database.url);
    let sources = crate::database::llm_gateway_migration::MigrationSources {
        store_dir: &config.orchestrator.store_dir,
        news_db: news_db.as_deref(),
        llm_instances: &config.providers.llm.instances,
    };
    let report = crate::database::llm_gateway_migration::migrate(database.pool(), &sources)
        .await
        .map_err(|error| {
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

pub(super) fn news_database_path(database_url: &str) -> Option<PathBuf> {
    let sqlite_url = database_url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let (filename, query) = sqlite_url.split_once('?').unwrap_or((sqlite_url, ""));
    // SQLx replaces the filename of an anonymous in-memory database with a generated name.
    if filename == ":memory:"
        || url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "mode" && value == "memory")
    {
        return None;
    }

    let options = SqliteConnectOptions::from_str(database_url)
        .expect("the primary database URL was already opened successfully");
    let database_path = options.get_filename();
    if database_path.as_os_str().is_empty() || database_path == Path::new(":memory:") {
        return None;
    }
    let parent = database_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let data_dir = if parent.ends_with("server") {
        parent.parent().unwrap_or_else(|| Path::new("."))
    } else {
        parent
    };
    Some(data_dir.join("news").join("news.sqlite"))
}

fn configured_news_llm(state: &AppState) -> Option<Arc<dyn news::Llm>> {
    let gateway = state.model_gateway.clone()?;
    let default_ref =
        crate::services::news::llm::default_provider_ref(&state.config.provider_defaults.llm);
    Some(Arc::new(crate::services::news::llm::NewsLlm::new(
        gateway,
        default_ref,
    )))
}

fn start_provider_health_scheduler(state: &AppState) {
    let control = Arc::clone(&state.admin_task_control);
    let background_default_enabled = state.config.orchestrator.enabled;
    let extra_active_refs: Arc<dyn Fn() -> Vec<String> + Send + Sync> = Arc::new(move || {
        let Ok(control) = control.lock() else {
            return Vec::new();
        };
        let settings = &control.background_settings;
        let background_enabled = control
            .background_enabled_override
            .or(settings.enabled)
            .unwrap_or(background_default_enabled);
        if !background_enabled {
            return Vec::new();
        }
        let mut refs = vec![
            settings.orchestrator_llm_provider.clone(),
            settings.worker_llm_provider.clone(),
        ];
        refs.extend(settings.wiki_chat_llm_provider.iter().cloned());
        refs.extend(
            settings
                .agents
                .values()
                .filter(|agent| agent.enabled)
                .filter_map(|agent| agent.provider_ref.clone()),
        );
        refs
    });
    crate::services::provider::health::ProviderHealthScheduler::start(
        state.provider_health.clone(),
        Arc::clone(&state.config),
        state.database.clone(),
        state.llm_usage.clone(),
        extra_active_refs,
        state.lifecycle.stopping().clone(),
    );
}

/// LLM metering, the gateway hub and the provider build context, wired before any provider is
/// built so database providers resolve credentials through the same hub the runtime uses.
struct GatewayWiring {
    usage_ledger: Arc<crate::services::llm_usage::LlmUsageLedger>,
    hub: Arc<crate::services::llm_gateway::LlmGatewayHub>,
    build_context: ProviderBuildContext,
    metering: crate::providers::llm::metered::MeteringDeps,
    health_target: ProviderHealthTarget,
}

impl GatewayWiring {
    async fn new(
        database: &Database,
        secret_resolver: &Arc<dyn SecretResolver>,
        config: &AppConfig,
    ) -> Self {
        let usage_ledger = Arc::new(crate::services::llm_usage::LlmUsageLedger::new(
            database.clone(),
        ));
        let (health_target, health_observer) = provider_health_observer_bridge();
        let metering = crate::providers::llm::metered::MeteringDeps::with_observer(
            Arc::clone(&usage_ledger),
            health_observer,
        );
        let pins = crate::database::llm_gateway_migration::StoredPins::new(
            database.pool().clone(),
            config.orchestrator.store_dir.clone(),
            news_database_path(&config.database.url),
        );
        let hub = Arc::new(
            crate::services::llm_gateway::LlmGatewayHub::new(
                Some(database.pool().clone()),
                Arc::clone(secret_resolver),
            )
            .with_pin_source(Arc::new(pins)),
        );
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

/// Builds providers in-process: the injected set or the deployment's local providers, then folds
/// in the database Provider Load Plan.
async fn materialized_state(
    config: AppConfig,
    database: Database,
    secret_resolver: Arc<dyn SecretResolver>,
    lifecycle: Arc<RuntimeLifecycle>,
    injected: Option<Arc<ProviderSet>>,
) -> Result<AppState, BootstrapError> {
    let gateway = GatewayWiring::new(&database, &secret_resolver, &config).await;
    let (plan, rows) = read_load_plan(&config, &database).await?;
    let resolver = Arc::clone(&secret_resolver);
    let metering = gateway.metering.clone();
    let build_context = gateway.build_context.clone();
    let gateway_entries =
        crate::services::task_flow::gateway_model_entries(&database, &config.orchestrator).await;
    // Model loading blocks; keep it off the reactor.
    let (config, loaded, materialization) = tokio::task::spawn_blocking(move || {
        let (config, mut base) = match injected {
            Some(providers) => state::loaded_from_provider_set(config, &providers)
                .map_err(|error| BootstrapError::WorkerRuntime(error.to_string()))?,
            None => {
                let base = crate::providers::load_local_with_metering(
                    &config,
                    Some(&metering),
                    &build_context,
                )
                .map_err(|_| ProviderStartupFailure::LocalLoad)?;
                (config, base)
            }
        };
        crate::providers::materialize_gateway_entries(
            &gateway_entries,
            &config,
            &build_context,
            Some(&metering),
            &mut base,
        );
        let (loaded, materialization) = apply_load_plan_with_metering(
            &config,
            base,
            rows,
            &plan,
            resolver.as_ref(),
            &build_context,
            Some(&metering),
        )
        .map_err(map_load_plan_failure)?;
        Ok::<_, BootstrapError>((config, loaded, materialization))
    })
    .await
    .map_err(|_| BootstrapError::StartupTask("provider_load"))??;
    let state = AppState::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        config,
        loaded,
        Some(database),
        Some(materialization.snapshot()),
        secret_resolver,
        lifecycle,
        GatewayRuntimeDependencies {
            usage_ledger: Some(gateway.usage_ledger),
            hub: gateway.hub,
        },
    );
    bind_provider_health_observer(gateway.health_target, &state);
    let _ = state.llm_gateway_hub.reload_snapshot().await;
    Ok(state)
}

/// Builds providers through the managed runtime: every startup provider is acquired and retained
/// before the deadline, then selected templates are prewarmed.
async fn managed_state(
    config: AppConfig,
    database: Database,
    secret_resolver: Arc<dyn SecretResolver>,
    lifecycle: Arc<RuntimeLifecycle>,
) -> Result<AppState, BootstrapError> {
    use crate::services::provider_runtime::{FactoryMaterializer, ProviderRuntimeManager};
    let runtime_config = config
        .provider_runtime
        .clone()
        .ok_or(ProviderStartupFailure::RuntimeManager)?;
    let gateway = GatewayWiring::new(&database, &secret_resolver, &config).await;
    let mut state = AppState::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        config.clone(),
        LoadedProviders::default(),
        Some(database.clone()),
        None,
        Arc::clone(&secret_resolver),
        Arc::clone(&lifecycle),
        GatewayRuntimeDependencies {
            usage_ledger: Some(gateway.usage_ledger),
            hub: gateway.hub,
        },
    );
    let builder = FactoryMaterializer::new_with_context(
        Arc::new(config.clone()),
        secret_resolver,
        runtime_config.estimated_peak_bytes.clone(),
        state.worker_supervisor.clone(),
        (*state.provider_build_context).clone(),
    )
    .map(|builder| builder.with_llm_metering(gateway.metering))
    .map_err(|_| ProviderStartupFailure::RuntimeManager)?;
    let estimates = Arc::new(
        crate::database::provider_runtime_estimates::DatabaseEstimateStore::load(database.clone())
            .await,
    );
    let manager = ProviderRuntimeManager::with_estimate_store(
        runtime_config.limits.clone(),
        Arc::new(builder),
        lifecycle.gate().clone(),
        Arc::new(crate::services::provider::runtime::OsMemoryProbe),
        estimates,
    )
    .map_err(|_| ProviderStartupFailure::RuntimeManager)?;
    manager.warn_overrides_above_budget(&runtime_config.estimated_peak_bytes);
    state = state.with_runtime_manager(manager.clone());
    bind_provider_health_observer(gateway.health_target, &state);
    let startup_deadline =
        tokio::time::Instant::now() + Duration::from_millis(runtime_config.startup_timeout_ms);
    for (kind, key) in startup_providers(&config) {
        let failure = || ProviderStartupFailure::StartupProvider {
            kind: kind.clone(),
            key: key.clone(),
        };
        let snapshot = crate::providers::deployment_provider_snapshot(&config, &kind, &key)
            .map_err(|_| failure())?;
        let lease = manager
            .acquire_deployment_until(snapshot, startup_deadline)
            .await
            .map_err(|_| failure())?;
        manager
            .retain_deployment(lease.version())
            .map_err(|_| failure())?;
        drop(lease);
    }
    if let (Some(database), Some(prewarm)) = (&state.database, &state.provider_prewarm) {
        let selected: Vec<(i64,)> = database
            .selected_prewarm_templates()
            .await
            .map_err(|_| ProviderStartupFailure::PrewarmSelection)?;
        for (id,) in selected {
            prewarm.template(id).await;
        }
    }
    Ok(state)
}

/// Services every source needs once providers exist. Memory never blocks startup; the rest do.
async fn prepare_services(state: &mut AppState) -> Result<(), BootstrapError> {
    prepare_memory(state);
    prepare_background(state).await?;
    prepare_enrollment(state).await?;
    prepare_device_push(state).await?;
    admin::auth::prepare(state)
        .await
        .map_err(BootstrapError::AdminAuth)?;
    Ok(())
}

async fn prepare_declared_assets(config: &AppConfig) -> Result<(), BootstrapError> {
    // Every declared local provider gets its model files on disk before the server binds. Files
    // already present are reused, so this costs nothing after the first start.
    let declared = config.clone();
    tokio::task::spawn_blocking(move || ensure_declared_assets(&declared))
        .await
        .map_err(|_| BootstrapError::StartupTask("model_preparation"))??;
    Ok(())
}

async fn recover_wiki_conversations(database: &Database) -> Result<(), BootstrapError> {
    let now_ms = crate::database::unix_seconds()
        .unwrap_or_default()
        .saturating_mul(1000);
    crate::database::wiki_conversations::mark_all_running_interrupted(database, now_ms)
        .await
        .map_err(|_| DatabaseError::Unavailable.into())
}

type ProviderHealthTarget =
    Arc<std::sync::Mutex<Option<crate::services::provider::health::ProviderHealth>>>;

/// Provider metering needs a health observer before `AppState` (which owns `ProviderHealth`)
/// exists; the bridge forwards to it once bound.
fn provider_health_observer_bridge() -> (
    ProviderHealthTarget,
    Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver>,
) {
    let target: ProviderHealthTarget = Arc::new(std::sync::Mutex::new(None));
    let observer_target = Arc::clone(&target);
    let observer: Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver> = Arc::new(
        move |provider: &crate::providers::config_catalog::ProviderRef,
              signal: crate::services::provider::health::HealthSignal| {
            if let Ok(guard) = observer_target.lock()
                && let Some(health) = guard.as_ref()
            {
                health.observe(provider, signal);
            }
        },
    );
    (target, observer)
}

fn bind_provider_health_observer(target: ProviderHealthTarget, state: &AppState) {
    if let Ok(mut guard) = target.lock() {
        *guard = Some(state.provider_health.clone());
    }
}

/// Installs the model files of every local provider the deployment declares.
///
/// This is the whole of startup's model handling: each provider knows its own files, and a file
/// that exists with content is reused without a request. Nothing is scanned, hashed or checksummed,
/// and a provider that publishes no files — every remote adapter — is skipped.
///
/// A declared provider whose files cannot be installed is a startup failure. The operator asked
/// for that model by configuring it, so finding out at boot beats discovering it on a request.
fn ensure_declared_assets(
    config: &AppConfig,
) -> Result<(), crate::providers::assets::ModelPreparationError> {
    ensure_declared_assets_with(config, crate::providers::assets::prepare_models)
}

pub(super) fn ensure_declared_assets_with(
    config: &AppConfig,
    mut prepare: impl FnMut(
        &str,
    ) -> Result<
        crate::providers::assets::ModelPreparation,
        crate::providers::assets::ModelPreparationError,
    >,
) -> Result<(), crate::providers::assets::ModelPreparationError> {
    let mut ensured: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for adapter in configured_local_adapters(config) {
        // Several instances may share one adapter; one ensure covers them all.
        if !ensured.insert(adapter) {
            continue;
        }
        prepare(adapter)?;
    }
    Ok(())
}

/// Adapters of every provider instance the deployment configures, deduplicated by adapter.
fn configured_local_adapters(config: &AppConfig) -> Vec<&'static str> {
    let mut adapters: Vec<&'static str> = config
        .providers
        .vad
        .instances
        .values()
        .map(|instance| instance.adapter())
        .chain(
            config
                .providers
                .asr
                .instances
                .values()
                .map(|instance| instance.adapter()),
        )
        .chain(
            config
                .providers
                .tts
                .instances
                .values()
                .map(|instance| instance.adapter()),
        )
        .collect();
    adapters.sort_unstable();
    adapters.dedup();
    adapters
}

/// Providers that must be ready before the server binds.
///
/// The deployment defaults for every kind, plus any TTS instance that asked to be preloaded. Each
/// one is acquired here so its model files are installed and its runtime is resident: a deployment
/// starts into a known-good state rather than making the first request pay for a download. A
/// provider that fails to materialize is a startup failure, not a deferred surprise.
pub fn startup_providers(config: &AppConfig) -> std::collections::BTreeSet<(String, String)> {
    let defaults = &config.provider_defaults;
    let mut required: std::collections::BTreeSet<(String, String)> = [
        ("vad", &defaults.vad),
        ("asr", &defaults.asr),
        ("llm", &defaults.llm),
        ("tts", &defaults.tts),
    ]
    .into_iter()
    .map(|(kind, key)| (kind.to_owned(), key.clone()))
    .collect();
    if config.vision.enabled
        && let Some(key) = config.effective_vision_llm_id()
    {
        required.insert(("llm".to_owned(), key.to_owned()));
    }
    for (key, instance) in &config.providers.tts.instances {
        if instance.preload() {
            required.insert(("tts".to_owned(), key.clone()));
        }
    }
    required
}

/// Memory is never a condition for starting: a vault that cannot open leaves `memory_core` empty.
/// Independent of `[wiki]`.
fn prepare_memory(state: &mut AppState) {
    if !state.config.memory.enabled {
        return;
    }
    let core = match crate::services::memory::MemoryCore::open(&state.config.memory) {
        Ok(core) => Arc::new(core),
        Err(cause) => {
            tracing::warn!(event = "memory_open_failed", code = cause.code());
            return;
        }
    };
    state.memory_core = Some(core.clone());
    if let Some(database) = state.database.clone() {
        tokio::spawn(reconcile_memory_at_startup(core, database));
    }
}

async fn reconcile_memory_at_startup(
    core: Arc<crate::services::memory::MemoryCore>,
    database: Arc<Database>,
) {
    use crate::services::memory::MemoryScope;
    // Without the whole Device list every vault would look like an orphan.
    let Ok(devices) = database.memory_device_identities().await else {
        tracing::warn!(
            event = "memory_reconcile_failed",
            reason = "devices_unreadable"
        );
        return;
    };
    let mut known: Vec<MemoryScope> = devices
        .iter()
        .map(|(device_id, kind)| MemoryScope::for_stored_device(device_id, kind))
        .collect();
    known.push(MemoryScope::deployment());
    let report = core.reconcile_all(&known).await;
    tracing::info!(
        event = "memory_reconciled",
        reconciled = report.reconciled,
        failed = report.failed,
        orphans = report.orphans.len(),
    );
}

async fn prepare_background(state: &mut AppState) -> Result<(), BootstrapError> {
    if let Some(persisted) =
        crate::services::task_flow::load_persisted_settings(&state.config.orchestrator.store_dir)
    {
        let mut guard = state
            .admin_task_control
            .lock()
            .expect("admin_task_control mutex poisoned");
        guard.background_enabled_override = persisted.enabled;
        guard.background_revision = persisted.revision.max(1);
        guard.background_settings = persisted;
    }
    crate::services::task_flow::install_server_media_runtime(state);
    let catalog = crate::services::task_flow::resolve_llm_provider_catalog(state).await;
    let memory = crate::services::task_flow::TaskMemoryAccess {
        core: state.memory_core.clone(),
        database: state.database.clone(),
    };
    let provider_health = state.provider_health.clone();
    let health_observer: Arc<dyn crate::providers::llm::metered::LlmOutcomeObserver> = Arc::new(
        move |provider: &crate::providers::config_catalog::ProviderRef,
              signal: crate::services::provider::health::HealthSignal| {
            provider_health.observe(provider, signal);
        },
    );
    // Startup is single-flow here; the blocking open does not hold up other tasks. The
    // orchestrator requires the vault; otherwise open it only when a wiki feature wants it.
    let wiki = if state.config.orchestrator.enabled || state.wiki_wanted() {
        state.get_or_init_wiki()
    } else {
        None
    };
    let runtime = crate::services::task_flow::init_from_app_config_with_catalog_and_observers(
        &state.config,
        &catalog,
        memory,
        crate::services::task_flow::LlmObservers {
            usage_ledger: state.llm_usage.clone(),
            health_observer: Some(health_observer),
            provider_build_context: Arc::clone(&state.provider_build_context),
        },
        wiki,
    )
    .await
    .map_err(BootstrapError::TaskFlow)?;
    if let Some(orch) = runtime.orchestrator.clone() {
        {
            let mut sub = orch.tasks().subscribe_all();
            let stopping_sub = state.lifecycle.stopping().clone();
            let notification_hub = state.notification_hub.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = stopping_sub.cancelled() => break,
                        item = sub.recv() => match item {
                            Some(orchestrator::FeedItem::Task(ref ev)) => {
                                if let Some(ref hub) = notification_hub
                                    && let Some(input) = crate::services::notification_hub::bridge::from_task_event(ev)
                                {
                                    let _ = hub.publish(input).await;
                                }
                            }
                            Some(orchestrator::FeedItem::Event(_)) => {}
                            Some(orchestrator::FeedItem::ResyncRequired) => {
                                tracing::warn!(
                                    event = "task_feed_resync_required",
                                    "Task feed subscriber lagged; continuing event loop"
                                );
                            }
                            None => break,
                        }
                    }
                }
            });
        }

        let stopping = state.lifecycle.stopping().clone();
        let autoflow = runtime.autoflow.clone();
        tokio::spawn(async move {
            stopping.cancelled().await;
            if let Some(autoflow) = autoflow {
                autoflow.shutdown().await;
            }
            let _ = orch.shutdown().await;
        });
    }
    state.orchestrator = runtime.orchestrator;
    state.model_gateway = runtime.model_gateway;
    state.autoflow_notify = Some(runtime.autoflow_notify);
    state.autoflow = runtime.autoflow;
    let _ = crate::services::task_flow::sync_orchestrator_from_state(state).await;
    Ok(())
}

async fn prepare_enrollment(state: &mut AppState) -> Result<(), BootstrapError> {
    state.enrollment_runtime = crate::services::device_enrollment::EnrollmentRuntime::prepare(
        &state.config.database.devices.enrollment,
    )
    .await
    .map_err(|_| BootstrapError::Enrollment)?;
    Ok(())
}

/// With `[device_push]` enabled the broker client is mandatory: refuse to start rather than
/// run with the channel silently off.
pub(super) async fn prepare_device_push(state: &AppState) -> Result<(), BootstrapError> {
    let Some(push) = state.device_push.as_ref() else {
        return Ok(());
    };
    push.connect_broker(
        state.lifecycle.stopping().clone(),
        state
            .database
            .as_ref()
            .map(|database| database.as_ref().clone()),
        Arc::clone(&state.device_presence),
    )
    .await
    .map_err(|err| BootstrapError::DevicePush(err.to_string()))
}

/// Load one CAM++ extractor outside the Tokio reactor. Speaker identification is optional:
/// its failure must not take down the ordinary voice pipeline.
async fn prepare_builtin_speaker(state: &mut AppState) {
    let threads = state.config.runtime.onnx.threads_for("campplus_sherpa");
    let built = tokio::task::spawn_blocking(move || {
        crate::providers::assets::prepare_models(crate::providers::speaker::ADAPTER_ID)
            .map_err(|_| crate::providers::speaker::SpeakerError::Unavailable)?;
        let extractor = crate::providers::speaker::build(threads)?;
        crate::workers::SpeakerRuntime::new(
            extractor,
            crate::workers::ProviderRuntimeAdmission::new(1, 1),
        )
    })
    .await;
    match built {
        Ok(Ok(runtime)) => {
            info!(
                subsystem = "voice.speaker",
                event = "builtin_speaker_ready",
                embedding_space = %runtime.embedding_space_id(),
                "builtin speaker engine ready"
            );
            state.speaker_runtime = Some(Arc::new(runtime));
        }
        Ok(Err(err)) => warn!(
            subsystem = "voice.speaker",
            event = "builtin_speaker_unavailable",
            reason = %err,
            "builtin speaker engine unavailable"
        ),
        Err(err) => warn!(
            subsystem = "voice.speaker",
            event = "builtin_speaker_init_failed",
            reason = %err,
            "builtin speaker worker failed to initialize"
        ),
    }
}

/// Derives the Provider Load Plan from the persisted graph plus the deployment's server provider
/// defaults.  Requirements never come from `AppConfig::effective_agent`, whose overrides describe
/// a single process-local agent rather than database intent.
async fn read_load_plan(
    config: &AppConfig,
    database: &Database,
) -> Result<(ProviderLoadPlan, Vec<DesiredProvider>), BootstrapError> {
    let plan = database
        .provider_load_plan(&config.provider_defaults)
        .await?;
    let rows = database.enabled_provider_rows().await?;
    Ok((plan, rows))
}

/// Folds the plan's database runtimes into the already-loaded snapshot.
///
/// A required provider whose key the deployment already occupies can never be resolved
/// unambiguously, so it is rejected before any credential is resolved or any model is prepared.
/// An optional collision is just an optional failure: the database instance stays unavailable and
/// its dependent non-default candidate is excluded, while boot continues.
fn apply_load_plan_with_metering(
    config: &AppConfig,
    mut loaded: LoadedProviders,
    rows: Vec<DesiredProvider>,
    plan: &ProviderLoadPlan,
    secrets: &dyn crate::database::secrets::SecretResolver,
    build_context: &ProviderBuildContext,
    metering: Option<&crate::providers::llm::metered::MeteringDeps>,
) -> Result<(LoadedProviders, DatabaseMaterialization), RequiredProviderUnavailable> {
    if let Some(row) = rows
        .iter()
        .find(|row| plan.is_required(&row.key) && loaded.has_loaded_key(&row.kind, &row.key))
    {
        return Err(RequiredProviderUnavailable {
            provider_key: row.key.clone(),
            failure: crate::providers::DatabaseRuntimeFailure::Runtime,
        });
    }
    let mut materialization = materialize_database_providers_with_context_and_metering(
        config,
        rows,
        plan,
        secrets,
        build_context,
        metering,
    )?;
    for collision in loaded.extend_database_without_collisions(materialization.take_loaded()) {
        materialization.mark_unavailable(
            &collision,
            crate::providers::DatabaseRuntimeFailure::Runtime,
        );
    }
    Ok((loaded, materialization))
}

fn map_load_plan_failure(error: RequiredProviderUnavailable) -> BootstrapError {
    tracing::error!(
        subsystem = "system",
        event = "required_provider_unavailable",
        outcome = "failure",
        provider_key = %error.provider_key,
        reason = ?error.failure,
        "required database provider is unavailable; refusing to bind the listener"
    );
    ProviderStartupFailure::RequiredUnavailable {
        provider_key: error.provider_key,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_database_path_skips_in_memory_sqlite() {
        for url in [
            "sqlite::memory:",
            "sqlite://:memory:",
            "sqlite://%3Amemory%3A",
            "sqlite://?mode=memory",
            "sqlite://news-test.db?mo%64e=memory&cache=shared",
        ] {
            assert_eq!(news_database_path(url), None, "{url}");
        }
    }

    #[test]
    fn news_database_path_uses_a_dedicated_directory() {
        assert_eq!(
            news_database_path("sqlite://data/server/vela.db?mode=rwc"),
            Some(PathBuf::from("data/news/news.sqlite"))
        );
        assert_eq!(
            news_database_path("sqlite://voice-agent.db"),
            Some(PathBuf::from("./news/news.sqlite"))
        );
    }
}
