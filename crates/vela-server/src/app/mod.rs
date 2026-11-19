use crate::{
    audio::VadSegmenterConfig,
    config::AppConfig,
    database::secrets::EnvSecretResolver,
    database::{Database, DatabaseError, DesiredProvider, ProviderLoadPlan},
    lifecycle::RuntimeLifecycle,
    protocol::{ClientMessage, ServerHello, parse_client_message},
    providers::{
        DatabaseMaterialization, LoadedProviders, ProviderBuildContext, ProviderSet,
        RequiredProviderUnavailable, materialize_database_providers_with_context_and_metering,
    },
    session::{
        ActiveTurnLimiter, OutboundMessage, SessionActor, SessionEvent, SessionRuntimes,
        SpeakerObserve, WriterEvent, WriterTurnOutcome,
    },
    workers::{AsrWorkerRuntime, LlmRuntime, TtsWorkerRuntime, VadWorkerRuntime},
};
use axum::{
    Router,
    extract::{
        Query, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, Request, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use thiserror::Error;
use tokio::{sync::mpsc, time::timeout};
use tokio_util::sync::CancellationToken;
use tower_http::trace::TraceLayer;
use tracing::{debug, info, warn};
use uuid::Uuid;

type ProviderHealthTarget =
    Arc<std::sync::Mutex<Option<crate::services::provider::health::ProviderHealth>>>;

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

pub(crate) mod admin;
mod assistant;
#[cfg(test)]
mod device_presence_ingest_tests;
mod enrollment;
mod knowledge_write_gate;
pub(crate) mod mcp_server;
#[cfg(test)]
mod provider_model_preparation_tests;
mod state;
mod transport;
mod wiki_sync;

#[cfg(test)]
#[path = "../../tests/support/admin_auth.rs"]
pub(crate) mod admin_web_token;

pub(crate) use knowledge_write_gate::{KnowledgeWriteGate, gate_knowledge_writes};
pub(crate) use state::GatewayRuntimeDependencies;
pub use state::{AppState, SessionProfileAdmissionError};
#[cfg(test)]
pub(crate) use wiki_sync::WikiSyncService;

/// Recovery command: returns the Admin Password to the public default. See `admin::auth`.
pub async fn reset_admin_password(config: &crate::config::DatabaseConfig) -> anyhow::Result<()> {
    admin::auth::reset_to_default(config).await
}

/// Application seam for tests and other callers that have already initialized providers.
pub async fn router_with_providers(
    config: AppConfig,
    providers: Arc<ProviderSet>,
) -> Result<Router, BootstrapError> {
    bootstrap_with_providers(config, providers).await
}

/// Public startup seam for deterministic bootstrap tests. SQLite opens, migrates and applies the
/// Provider Load Plan before the application router exists; the injected providers keep model
/// loading outside this seam.
pub async fn bootstrap_with_providers(
    config: AppConfig,
    providers: Arc<ProviderSet>,
) -> Result<Router, BootstrapError> {
    bootstrap_with_providers_and_secret_resolver(config, providers, Arc::new(EnvSecretResolver))
        .await
}

/// Same bootstrap for deployments that own secret resolution, so database provider credentials
/// resolve through the same abstraction production uses.
pub async fn bootstrap_with_providers_and_secret_resolver(
    config: AppConfig,
    providers: Arc<ProviderSet>,
    secret_resolver: Arc<dyn crate::database::secrets::SecretResolver>,
) -> Result<Router, BootstrapError> {
    let database = Database::connect(&config.database).await?;
    let usage_ledger = Arc::new(crate::services::llm_usage::LlmUsageLedger::new(
        database.clone(),
    ));
    let (health_target, health_observer) = provider_health_observer_bridge();
    let metering = crate::providers::llm::metered::MeteringDeps::with_observer(
        Arc::clone(&usage_ledger),
        health_observer,
    );
    recover_wiki_conversations(&database).await?;
    let (plan, rows) = read_load_plan(&config, &database).await?;
    let llm_gateway_hub = Arc::new(crate::services::llm_gateway::LlmGatewayHub::new(
        Some(database.pool().clone()),
        Arc::clone(&secret_resolver),
    ));
    let _ = llm_gateway_hub.reload_snapshot().await;
    let provider_build_context = ProviderBuildContext::from_hub(&llm_gateway_hub);
    let (config, loaded) = state::loaded_from_provider_set(config, &providers)
        .map_err(|error| BootstrapError::WorkerRuntime(error.to_string()))?;
    let (loaded, materialization) = apply_load_plan_with_metering(
        &config,
        loaded,
        rows,
        &plan,
        secret_resolver.as_ref(),
        &provider_build_context,
        Some(&metering),
    )
    .map_err(map_load_plan_failure)?;
    let lifecycle = new_lifecycle(&config);
    let mut state = AppState::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        config,
        loaded,
        Some(database),
        Some(materialization.snapshot()),
        secret_resolver,
        lifecycle,
        GatewayRuntimeDependencies {
            usage_ledger: Some(usage_ledger),
            hub: llm_gateway_hub,
        },
    );
    bind_provider_health_observer(health_target, &state);
    let _ = state.llm_gateway_hub.reload_snapshot().await;
    prepare_memory(&mut state);
    prepare_background(&mut state).await?;
    prepare_enrollment(&mut state).await?;
    prepare_device_push(&state).await?;
    admin::auth::prepare(&state)
        .await
        .map_err(|_| DatabaseError::Unavailable)?;
    state
        .system_metrics
        .clone()
        .start(state.lifecycle.listening().clone());
    Ok(router_with_state(state))
}

/// A lifecycle that owns its own signals, for a process that has nothing outside it to stop.
pub fn new_lifecycle(config: &AppConfig) -> Arc<RuntimeLifecycle> {
    RuntimeLifecycle::new(Duration::from_millis(config.shutdown.grace_ms))
}

/// The same, from the raw configured grace.  Test routers that build their own `AppConfig` use
/// this so they run under the deadline their configuration actually names.
pub fn new_lifecycle_from_grace_ms(grace_ms: u64) -> Arc<RuntimeLifecycle> {
    RuntimeLifecycle::new(Duration::from_millis(grace_ms))
}

async fn recover_wiki_conversations(database: &Database) -> Result<(), BootstrapError> {
    let now_ms = crate::database::unix_seconds()
        .unwrap_or_default()
        .saturating_mul(1000);
    crate::database::wiki_conversations::mark_all_running_interrupted(database, now_ms)
        .await
        .map_err(|_| DatabaseError::Unavailable.into())
}

pub fn router_with_state(mut state: AppState) -> Router {
    // The stream outlives `listening` until `stopping`, so the snapshot keeps publishing the
    // shutting-down readiness and draining session count while Admins still watch.
    state
        .system_live()
        .start(state.lifecycle.stopping().clone());
    if !state
        .provider_health_scheduler_started
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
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
    if let Some(ref hub) = state.notification_hub {
        hub.start_workers(state.lifecycle.stopping().clone());
    }
    if !state
        .llm_gateway_refresh_started
        .swap(true, std::sync::atomic::Ordering::AcqRel)
        && state.database.is_some()
    {
        let _refresh_loop = state.llm_gateway_hub.spawn_proactive_refresh_loop(
            Duration::from_secs(60),
            300,
            state.lifecycle.stopping().clone(),
        );
    }
    if !state
        .reminder_scheduler_started
        .swap(true, std::sync::atomic::Ordering::AcqRel)
        && let Some(database) = state.database.clone()
    {
        crate::services::reminder_scheduler::start_with_wake(
            crate::database::notifications::DeviceNotifications::new((*database).clone()),
            state.active_device_sessions.clone(),
            state.notification_hub.clone(),
            state.device_push.clone(),
            state.lifecycle.stopping().clone(),
        );
    }
    state.system_mcp = Some(Arc::new(
        crate::tools::system_mcp::SystemMcp::new(
            state.config.system_mcp.enabled,
            state.system_status(),
            state.system_metrics.clone(),
            state.config.llm.max_tool_result_chars,
        )
        .with_system_logs(state.system_logs.clone())
        .with_discovery(state.external_mcp.clone(), state.secret_resolver.clone())
        .with_notification_hub(state.notification_hub.clone()),
    ));
    if state.wiki_engine.is_none()
        && (state.config.wiki.enabled
            || state.config.wiki.sync.enabled
            || state.config.wiki.mcp.enabled
            || crate::tools::knowledge_mcp::persisted_settings_exist(
                &state.config.orchestrator.store_dir,
            ))
        && let Ok(engine) = crate::services::task_flow::open_wiki_engine(&state.config.wiki)
    {
        state.wiki_engine = Some(engine);
    }
    if (state.config.wiki.enabled || state.config.wiki.sync.enabled)
        && let Some(engine) = state.wiki_engine.as_deref()
    {
        let _ = state.get_or_init_wiki_vault(engine);
    }
    if state.wiki_engine.is_some() {
        let _ = state.get_or_init_knowledge_mcp();
    }
    wiki_sync::start_if_enabled(&state);
    let vision_enabled = state.config.vision.enabled;
    let vision_config = state.config.vision.clone();
    let router = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route_layer(transport::cors::layer())
        .route(
            "/voice/ota/",
            get(enrollment::ota::handler)
                .post(enrollment::ota::handler)
                .options(enrollment::ota::options)
                .layer(middleware::from_fn(enrollment::ota::cors_response)),
        )
        .route(
            "/voice/v1/",
            get(transport::websocket::handler).layer(transport::cors::layer()),
        );
    let router = if state.config.database.devices.enrollment.enabled {
        router
            .route(
                "/voice/ota",
                get(enrollment::ota::handler)
                    .post(enrollment::ota::handler)
                    .options(enrollment::ota::options)
                    .layer(middleware::from_fn(enrollment::ota::cors_response)),
            )
            .route(
                "/voice/ota/activate",
                axum::routing::post(enrollment::ota::activate)
                    .options(enrollment::ota::options)
                    .layer(middleware::from_fn(enrollment::ota::cors_response)),
            )
            .route(
                "/voice/ota/activate/",
                axum::routing::post(enrollment::ota::activate)
                    .options(enrollment::ota::options)
                    .layer(middleware::from_fn(enrollment::ota::cors_response)),
            )
    } else {
        router
    };
    let router = if vision_enabled {
        router.route(
            "/mcp/vision/explain",
            get(transport::vision::get_handler)
                .post(transport::vision::post_handler)
                .options(transport::vision::options_handler)
                .layer(transport::vision::body_limit(
                    vision_config.max_image_bytes,
                    vision_config.max_question_bytes,
                ))
                .layer(middleware::map_response(transport::vision::cors_response)),
        )
    } else {
        router
    };
    let router = if state.config.api.enabled {
        router.nest(
            "/api/admin",
            admin::router(state.clone()).layer(transport::cors::layer()),
        )
    } else {
        router
    };
    router
        .merge(mcp_server::router(&state))
        .with_state(state)
        // Never include query parameters here: browser compatibility may carry an auth token.
        .layer(
            TraceLayer::new_for_http()
                .on_request(())
                .on_response(())
                .make_span_with(|request: &Request<_>| {
                    tracing::debug_span!(
                        "http_request",
                        request_id = tracing::field::Empty,
                        method = %request.method(),
                        path = request.uri().path()
                    )
                }),
        )
}

/// Builds the public application only after local provider validation and warmup succeed.
pub async fn application(config: AppConfig) -> Result<Router, BootstrapError> {
    startup(config).await
}

/// Production startup orders the database dependency before provider initialization and listener
/// binding. Database failure is therefore always a pre-bind failure.
pub async fn startup(config: AppConfig) -> Result<Router, BootstrapError> {
    let lifecycle = RuntimeLifecycle::from_config(&config);
    startup_with_lifecycle(config, lifecycle).await
}

/// Production startup on a lifecycle the caller owns.
///
/// Handing the lifecycle in rather than building it here is what lets the process owner drive the
/// same ordered shutdown the router's own components see: it holds the gate the WebSocket boundary,
/// the admission resolver and the External MCP limiter all ask, and the drain registry those
/// sessions register with. A caller that only wants a router uses [`startup`].
pub async fn startup_with_lifecycle(
    config: AppConfig,
    lifecycle: Arc<RuntimeLifecycle>,
) -> Result<Router, BootstrapError> {
    startup_with_lifecycle_and_secret_resolver(config, lifecycle, Arc::new(EnvSecretResolver)).await
}

/// Production startup seam for deployments that own secret resolution.  The runtime receives
/// only this abstraction; provider adapters never read a resolver backend directly.
pub async fn startup_with_lifecycle_and_secret_resolver(
    config: AppConfig,
    lifecycle: Arc<RuntimeLifecycle>,
    secret_resolver: Arc<dyn crate::database::secrets::SecretResolver>,
) -> Result<Router, BootstrapError> {
    let database = Database::connect(&config.database).await?;
    recover_wiki_conversations(&database).await?;
    config.validate().map_err(|_| BootstrapError::Provider)?;
    // Every local provider this deployment declares gets its model files on disk before the server
    // binds, whether or not its runtime is built yet. Files already present are reused, so this
    // costs nothing after the first start and never hashes a model. Model-free adapters simply
    // have no asset registration, including the qualification adapters.
    let declared = config.clone();
    tokio::task::spawn_blocking(move || ensure_declared_assets(&declared))
        .await
        .map_err(|_| BootstrapError::Provider)??;
    if config.provider_runtime.is_some() {
        return managed_startup(config, database, secret_resolver, lifecycle).await;
    }
    let usage_ledger = Arc::new(crate::services::llm_usage::LlmUsageLedger::new(
        database.clone(),
    ));
    let (health_target, health_observer) = provider_health_observer_bridge();
    let metering = crate::providers::llm::metered::MeteringDeps::with_observer(
        Arc::clone(&usage_ledger),
        health_observer,
    );
    let llm_gateway_hub = Arc::new(crate::services::llm_gateway::LlmGatewayHub::new(
        Some(database.pool().clone()),
        Arc::clone(&secret_resolver),
    ));
    let _ = llm_gateway_hub.reload_snapshot().await;
    let provider_build_context = ProviderBuildContext::from_hub(&llm_gateway_hub);
    let (plan, rows) = read_load_plan(&config, &database).await?;
    // Provider runtimes are built here; their model files are already on disk from the pass above.
    let startup_config = config.clone();
    let startup_secret_resolver = Arc::clone(&secret_resolver);
    let startup_metering = metering.clone();
    let startup_build_context = provider_build_context.clone();
    let (loaded, materialization) = tokio::task::spawn_blocking(move || {
        let local = crate::providers::load_local_with_metering(
            &startup_config,
            Some(&startup_metering),
            &startup_build_context,
        )
        .map_err(|_| BootstrapError::Provider)?;
        apply_load_plan_with_metering(
            &startup_config,
            local,
            rows,
            &plan,
            startup_secret_resolver.as_ref(),
            &startup_build_context,
            Some(&startup_metering),
        )
        .map_err(map_load_plan_failure)
    })
    .await
    .map_err(|_| BootstrapError::Provider)??;
    let mut state = AppState::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        config,
        loaded,
        Some(database),
        Some(materialization.snapshot()),
        secret_resolver,
        lifecycle,
        GatewayRuntimeDependencies {
            usage_ledger: Some(usage_ledger),
            hub: llm_gateway_hub,
        },
    );
    bind_provider_health_observer(health_target, &state);
    let _ = state.llm_gateway_hub.reload_snapshot().await;
    prepare_builtin_speaker(&mut state).await;
    prepare_memory(&mut state);
    prepare_background(&mut state).await?;
    prepare_enrollment(&mut state).await?;
    prepare_device_push(&state).await?;
    admin::auth::prepare(&state)
        .await
        .map_err(|_| DatabaseError::Unavailable)?;
    state
        .system_metrics
        .clone()
        .start(state.lifecycle.listening().clone());
    Ok(router_with_state(state))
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

fn ensure_declared_assets_with(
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

async fn managed_startup(
    config: AppConfig,
    database: Database,
    secret_resolver: Arc<dyn crate::database::secrets::SecretResolver>,
    lifecycle: Arc<RuntimeLifecycle>,
) -> Result<Router, BootstrapError> {
    use crate::services::provider_runtime::{FactoryMaterializer, ProviderRuntimeManager};
    let runtime_config = config
        .provider_runtime
        .as_ref()
        .ok_or(BootstrapError::Provider)?;
    let loaded = crate::providers::LoadedProviders::default();
    let mut state = AppState::new_with_database_runtime_snapshot_resolver_and_shutdown(
        config.clone(),
        loaded,
        Some(database),
        None,
        secret_resolver.clone(),
        lifecycle.clone(),
    );
    let _ = state.llm_gateway_hub.reload_snapshot().await;
    let (health_target, health_observer) = provider_health_observer_bridge();
    let builder = FactoryMaterializer::new_with_context(
        Arc::new(config.clone()),
        secret_resolver,
        runtime_config.estimated_peak_bytes.clone(),
        state.worker_supervisor.clone(),
        (*state.provider_build_context).clone(),
    )
    .map(|builder| {
        builder.with_llm_metering(crate::providers::llm::metered::MeteringDeps::with_observer(
            Arc::clone(
                state
                    .llm_usage
                    .as_ref()
                    .expect("database-backed usage ledger"),
            ),
            Arc::clone(&health_observer),
        ))
    })
    .map_err(|_| BootstrapError::Provider)?;
    let manager = ProviderRuntimeManager::new(
        runtime_config.limits.clone(),
        Arc::new(builder),
        lifecycle.gate().clone(),
    )
    .map_err(|_| BootstrapError::Provider)?;
    state = state.with_runtime_manager(manager.clone());
    bind_provider_health_observer(health_target, &state);
    let startup_deadline =
        tokio::time::Instant::now() + Duration::from_millis(runtime_config.startup_timeout_ms);
    for (kind, key) in startup_providers(&config) {
        let snapshot = crate::providers::deployment_provider_snapshot(&config, &kind, &key)
            .map_err(|_| BootstrapError::Provider)?;
        let lease = manager
            .acquire_deployment_until(snapshot.clone(), startup_deadline)
            .await
            .map_err(|_| BootstrapError::Provider)?;
        manager
            .retain_deployment(lease.version())
            .map_err(|_| BootstrapError::Provider)?;
        drop(lease);
    }
    if let (Some(database), Some(prewarm)) = (&state.database, &state.provider_prewarm) {
        let selected: Vec<(i64,)> = database
            .selected_prewarm_templates()
            .await
            .map_err(|_| BootstrapError::Provider)?;
        for (id,) in selected {
            prewarm.template(id).await;
        }
    }
    prepare_builtin_speaker(&mut state).await;
    prepare_memory(&mut state);
    prepare_background(&mut state).await?;
    prepare_enrollment(&mut state).await?;
    prepare_device_push(&state).await?;
    admin::auth::prepare(&state)
        .await
        .map_err(|_| DatabaseError::Unavailable)?;
    state
        .system_metrics
        .clone()
        .start(state.lifecycle.listening().clone());
    Ok(router_with_state(state))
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
    let runtime = crate::services::task_flow::init_from_app_config_with_catalog_and_observers(
        &state.config,
        &catalog,
        memory,
        Arc::clone(&state.provider_build_context),
        state.llm_usage.clone(),
        Some(health_observer),
    )
    .await
    .map_err(BootstrapError::TaskFlow)?;
    if let (Some(task_mgr), Some(orch)) =
        (runtime.task_manager.clone(), runtime.orchestrator.clone())
    {
        if let Ok(mut sub) = task_mgr.subscribe_all() {
            let stopping_sub = state.lifecycle.stopping().clone();
            let notification_hub = state.notification_hub.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = stopping_sub.cancelled() => break,
                        item = sub.recv() => match item {
                            Some(orchestrator_flow_rs::TaskFeedItem::Event(ref ev)) => {
                                if let Some(ref hub) = notification_hub
                                    && let Some(input) = crate::services::notification_hub::bridge::from_task_event(ev)
                                {
                                    let _ = hub.publish(input).await;
                                }
                            }
                            Some(orchestrator_flow_rs::TaskFeedItem::ResyncRequired) => {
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
        tokio::spawn(async move {
            stopping.cancelled().await;
            let _ = task_mgr.shutdown().await;
            let _ = orch.shutdown().await;
        });
    }
    state.wiki_engine = runtime.wiki_engine;
    state.orchestrator = runtime.orchestrator;
    state.task_manager = runtime.task_manager;
    state.autoflow_notify = Some(runtime.autoflow_notify);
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
async fn prepare_device_push(state: &AppState) -> Result<(), BootstrapError> {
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
    BootstrapError::Provider
}

/// Liveness.  It answers exactly one question — is this process running — and deliberately
/// depends on nothing else.
///
/// A database that has gone away, an External MCP server that is refusing connections, or a
/// shutdown that has begun must not make this route fail: doing so would tell an orchestrator to
/// kill a process that is still serving the Voice Sessions it already admitted, and those sessions
/// hold the only copy of their Dialogue History.
async fn health() -> &'static str {
    "ok"
}

/// Readiness.  It answers whether this process can accept a *new* connection, and reports only the
/// application-owned dependencies that decide that.
///
/// The route is deliberately thin: it delegates to [`AppState::readiness`] and returns the bounded
/// class it produced.  There is no admission, no Device lookup, no External MCP discovery and no
/// provider or secret reload on this path — see that method for why each of those belongs to a
/// session instead of to a probe.
async fn ready(State(state): State<AppState>) -> Response {
    let readiness = state.readiness().await;
    if !readiness.is_ready() {
        warn!(
            event = "readiness_degraded",
            reason = readiness.as_str(),
            "The process is running but cannot accept a new Voice connection"
        );
        return (StatusCode::SERVICE_UNAVAILABLE, readiness.as_str()).into_response();
    }
    (StatusCode::OK, "ready").into_response()
}

#[derive(Debug, Error)]
pub enum BootstrapError {
    #[error(transparent)]
    TaskFlow(#[from] crate::services::task_flow::TaskFlowError),
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error("provider_startup_failed")]
    Provider,
    #[error("worker_runtime_startup_failed: {0}")]
    WorkerRuntime(String),
    #[error("provider_models_startup_failed: {0}")]
    ProviderModels(#[from] crate::providers::assets::ModelPreparationError),
    #[error("enrollment_prompt_startup_failed: prepare 24kHz mono PCM16 WAV assets")]
    Enrollment,
    #[error("device_push_startup_failed: {0}")]
    DevicePush(String),
}
