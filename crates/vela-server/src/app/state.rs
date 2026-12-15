use crate::{
    config::{AppConfig, SileroOnnxConfig, VadInstanceConfig},
    database::{
        Database, DesiredProvider, DeviceAdmissionError, EnrollmentCleaner,
        history::{HistoryArchive, HistoryWriter, HistoryWriterMetrics, TranscriptCapture},
        secrets::{EnvSecretResolver, SecretResolver},
    },
    lifecycle::{AdmissionGate, Readiness, RuntimeLifecycle},
    providers::capacity::WorkerPool,
    providers::{
        DatabaseRuntimeSnapshot, LoadedProviders, LoadedVad, ProviderCatalog, ProviderSet,
        RuntimeCatalog,
    },
    services::provider_diagnostic::{ProviderDiagnosticLimiter, ProviderDiagnosticService},
    session::{
        ActiveTurnLimiter, EffectiveSessionProfile, ProfileUnavailable, WriterOutcomeProbe,
        resolve_effective_session_profile_with_override,
    },
    telemetry::TracingTelemetry,
    tools::external_mcp::{ExternalMcpAdmission, ExternalMcpManager, SessionExternalMcp},
    workers::{
        AsrWorkerRuntime, LlmRuntime, TtsWorkerRuntime, VadWorkerRuntime, WorkerRuntimeConfig,
        WorkerSupervisor,
    },
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_IDEMPOTENCY_ENTRIES: usize = 256;

/// Mutable control-plane state for Admin Background settings and
/// idempotent job submission keys.
#[derive(Debug)]
pub(crate) struct AdminTaskControlState {
    pub background_enabled_override: Option<bool>,
    pub background_settings: crate::services::task_flow::PersistedBackgroundSettings,
    pub background_revision: i64,
    /// Maps `Idempotency-Key` -> `(request_fingerprint, task_id)`.
    pub idempotency_ledger: HashMap<String, (String, String)>,
    pub idempotency_order: VecDeque<String>,
}

impl AdminTaskControlState {
    pub(crate) fn get_idempotent(&self, key: &str) -> Option<(String, String)> {
        self.idempotency_ledger.get(key).cloned()
    }

    pub(crate) fn insert_idempotent(&mut self, key: String, fingerprint: String, task_id: String) {
        if !self.idempotency_ledger.contains_key(&key) {
            while self.idempotency_order.len() >= MAX_IDEMPOTENCY_ENTRIES {
                if let Some(evicted) = self.idempotency_order.pop_front() {
                    self.idempotency_ledger.remove(&evicted);
                }
            }
            self.idempotency_order.push_back(key.clone());
        }
        self.idempotency_ledger.insert(key, (fingerprint, task_id));
    }
}

impl Default for AdminTaskControlState {
    fn default() -> Self {
        Self {
            background_enabled_override: None,
            background_settings: Default::default(),
            background_revision: 1,
            idempotency_ledger: HashMap::new(),
            idempotency_order: VecDeque::new(),
        }
    }
}

/// Application-owned state. Production sessions resolve a fixed runtime snapshot from catalogs.
pub(crate) struct GatewayRuntimeDependencies {
    pub usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    pub hub: Arc<crate::services::llm_gateway::LlmGatewayHub>,
}

#[derive(Clone)]
pub struct AppState {
    /// The single `Wiki` (vault lock owner) shared by Knowledge MCP and Git sync.
    pub(crate) wiki: Arc<std::sync::OnceLock<wiki::Wiki>>,
    /// Serializes the first open of `wiki`: a second concurrent open would only get a reader.
    wiki_open_lock: Arc<std::sync::Mutex<()>>,
    /// Git sync is initialized once per server lifetime and shared by HTTP/SSE callers.
    pub(crate) wiki_sync_service: Arc<std::sync::OnceLock<Arc<super::wiki_sync::WikiSyncService>>>,
    /// Sync settings (TOML or saved from the admin web) and the git auth they choose.
    pub(crate) wiki_sync: Arc<super::wiki_sync::WikiSyncControl>,
    /// One shared Knowledge file poller for all Admin SSE connections.
    pub(super) knowledge_event_hub: Arc<super::admin::knowledge::events::KnowledgeEventHub>,
    pub(crate) knowledge_write_gate: Arc<super::KnowledgeWriteGate>,
    /// `None` when `[memory]` is off or the vault could not open; the server runs either way.
    pub memory_core: Option<Arc<crate::services::memory::MemoryCore>>,
    pub orchestrator: Option<Arc<orchestrator::Orchestrator>>,
    pub(crate) model_gateway:
        Option<Arc<crate::services::task_flow::model_gateway::ServerModelGateway>>,
    pub(crate) news: Option<news::News>,
    pub autoflow_notify: Option<Arc<tokio::sync::Notify>>,
    pub(crate) autoflow: Option<crate::services::task_flow::autoflow::AutoFlowHandle>,
    pub(crate) admin_task_control: Arc<std::sync::Mutex<AdminTaskControlState>>,
    pub(crate) wiki_chat_admission: Arc<tokio::sync::Semaphore>,
    pub(crate) skill_write_lock: Arc<tokio::sync::Mutex<()>>,
    /// Monotonic process-local start marker used only by the safe Admin system summary.
    pub started_at: Instant,
    pub active_device_sessions: Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
    pub device_presence: Arc<crate::services::device::presence::DevicePresence>,
    /// Set by `app::start_background`: every long-lived task belongs to state at most once.
    pub(crate) background_started: Arc<std::sync::atomic::AtomicBool>,
    pub llm_gateway_hub: Arc<crate::services::llm_gateway::LlmGatewayHub>,
    pub(crate) inference_api: Arc<crate::services::inference_api::InferenceApi>,
    pub(crate) provider_build_context: Arc<crate::providers::ProviderBuildContext>,
    /// Process-local provider health observations shared by Admin and provider traffic.
    pub(crate) provider_health: crate::services::provider::health::ProviderHealth,
    /// Metadata-only token counters, shared by all materialized LLM adapters.
    pub(crate) llm_usage: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    /// The periodic flush worker is held with application state and cancelled by lifecycle.
    pub(crate) _llm_usage_flush_worker: Option<Arc<crate::services::llm_usage::UsageFlushWorker>>,
    pub notification_hub: Option<Arc<crate::services::notification_hub::NotificationHub>>,
    /// Crawl execution admission, storage and the optional wiki publisher share one lifetime.
    pub(crate) crawl_service: Arc<std::sync::OnceLock<Arc<crate::services::crawl::CrawlService>>>,
    /// Present only when `[device_push]` is enabled.
    pub device_push: Option<Arc<crate::services::device_push::DevicePush>>,
    pub(crate) system_mcp: Option<Arc<crate::tools::system_mcp::SystemMcp>>,
    pub(crate) knowledge_mcp:
        Arc<std::sync::OnceLock<crate::tools::knowledge_mcp::KnowledgeMcpHandles>>,
    pub system_metrics: Arc<crate::services::system_metrics::SystemMetrics>,
    pub(crate) system_live:
        Arc<std::sync::OnceLock<Arc<crate::services::system::live::SystemLive>>>,
    pub system_logs: Arc<crate::services::system_logs::SystemLogHub>,
    pub(crate) web_assistant: Arc<super::assistant::WebAssistantAuth>,
    /// Admin Password login status mirrored in memory for the Admin token check.
    pub(crate) admin_auth: Arc<super::admin::auth::AdminAuthState>,
    /// Identity of this process incarnation, pinned into enrollment drafts as provenance so a
    /// restart can detect a stale runtime and repin a still-compatible draft.
    pub runtime_id: String,
    pub(crate) deployment_snapshots: Vec<DesiredProvider>,
    pub(crate) provider_prewarm: Option<Arc<crate::services::provider_prewarm::ProviderPrewarm>>,
    pub config: Arc<AppConfig>,
    pub providers: Arc<ProviderCatalog>,
    pub runtimes: Arc<RuntimeCatalog>,
    /// One process-owned CAM++ extractor shared by enrollment and voice sessions.
    pub speaker_runtime: Option<Arc<crate::workers::SpeakerRuntime>>,
    pub provider_runtime_manager:
        Option<Arc<crate::services::provider_runtime::ProviderRuntimeManager>>,
    /// One process-wide diagnostic boundary shared by all future Admin provider-test routes.
    pub provider_diagnostics: Arc<ProviderDiagnosticService>,
    pub worker_supervisor: Arc<WorkerSupervisor>,
    pub active_turn_limiter: Arc<ActiveTurnLimiter>,
    pub pilot_admission: crate::session::pilot::PilotAdmission,
    /// Required for a ready application. None represents incomplete injected state and fails closed.
    pub database: Option<Arc<Database>>,
    pub database_runtime_snapshot: Option<Arc<DatabaseRuntimeSnapshot>>,
    pub secret_resolver: Arc<dyn SecretResolver>,
    /// Application-owned External MCP resolution: one shared transport and one process-global
    /// per-server call limiter for every session.  `None` only when the shared transport could
    /// not be built, which leaves every bound server fail-soft unavailable.
    pub external_mcp: Option<Arc<ExternalMcpManager>>,
    /// Database-side, fail-soft External MCP admission. `None` when the database or the shared
    /// External MCP transport is unavailable.
    pub(crate) external_mcp_admission: Option<ExternalMcpAdmission>,
    /// The optional Persistent Transcript: the one archival writer every session shares plus the
    /// retention job. None only in incomplete injected state without the required database.
    pub history: Option<Arc<HistoryArchive>>,
    /// Independent from transcript capture: pending enrollment correctness never depends on this
    /// task, but terminal retention must remain bounded when enrollment is enabled.
    pub enrollment_cleaner: Option<Arc<EnrollmentCleaner>>,
    /// Static prompt assets and independent capacity for connections awaiting an Enrollment Claim.
    pub enrollment_runtime: Option<Arc<crate::services::device_enrollment::EnrollmentRuntime>>,
    /// The application-owned lifecycle: one admission/work gate, the drain registry, and the
    /// ordered shutdown that uses them.  A session holds nothing of it but its own registration.
    pub lifecycle: Arc<RuntimeLifecycle>,
    /// Test-only; see [`WriterOutcomeProbe`]. Production leaves it unset.
    pub writer_outcome_probe: Option<Arc<dyn WriterOutcomeProbe>>,
}

/// Opens the shared `Wiki` once, from `[wiki] vault_dir`. Blocking.
fn open_shared_wiki(
    cell: &std::sync::OnceLock<wiki::Wiki>,
    lock: &std::sync::Mutex<()>,
    config: &AppConfig,
    sync: &super::wiki_sync::WikiSyncControl,
) -> Option<wiki::Wiki> {
    if let Some(wiki) = cell.get() {
        return Some(wiki.clone());
    }
    let _opening = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(wiki) = cell.get() {
        return Some(wiki.clone());
    }
    let vault_dir = &config.wiki.vault_dir;
    let remote = sync.remote();
    let opened = std::fs::create_dir_all(vault_dir)
        .map_err(|error| wiki::WikiError::Io(error.to_string()))
        .and_then(|()| {
            wiki::Wiki::builder(wiki::WikiConfig::new(vault_dir))
                .remote(Arc::new(remote))
                .open()
        });
    match opened {
        Ok(opened) => Some(cell.get_or_init(|| opened).clone()),
        Err(error) => {
            tracing::warn!(event = "wiki_open_failed", %error, "Shared wiki could not open");
            None
        }
    }
}

impl AppState {
    /// The admission/work gate every new piece of work passes before it starts.
    pub fn admission_gate(&self) -> &Arc<AdmissionGate> {
        self.lifecycle.gate()
    }

    pub(crate) fn get_or_init_crawl_service(
        &self,
    ) -> Option<Arc<crate::services::crawl::CrawlService>> {
        if let Some(service) = self.crawl_service.get() {
            return Some(Arc::clone(service));
        }
        let database = self.database.clone()?;
        let service = Arc::new(
            crate::services::crawl::CrawlService::new(
                database,
                Arc::clone(&self.secret_resolver),
                None,
                self.lifecycle.stopping().clone(),
            )
            .with_wiki_opener(self.wiki_opener())
            .with_notification_hub(self.notification_hub.clone()),
        );
        let _ = self.crawl_service.set(service);
        self.crawl_service.get().cloned()
    }

    /// Registers this connection with the drain registry before it begins work.
    ///
    /// A session that never registers cannot be observed draining and cannot be issued a
    /// controlled close, so registration happens here rather than anywhere the session decides it
    /// has become worth counting.
    pub fn register_session(&self) -> crate::lifecycle::DrainRegistration {
        self.lifecycle.drain().register()
    }

    pub(crate) fn get_or_init_knowledge_mcp(
        &self,
    ) -> Option<Arc<crate::tools::knowledge_mcp::KnowledgeMcp>> {
        if let Some(existing) = self.knowledge_mcp.get() {
            return Some(Arc::clone(&existing.mcp));
        }
        let wiki = self.get_or_init_wiki()?;
        let built = crate::tools::knowledge_mcp::KnowledgeMcp::from_config_pair(
            wiki,
            Arc::clone(&self.knowledge_write_gate),
            self.autoflow_notify.clone(),
            &self.config.wiki.mcp,
            Some(self.config.orchestrator.store_dir.as_path()),
        );
        let _ = self.knowledge_mcp.set(built);
        self.knowledge_mcp
            .get()
            .map(|handles| Arc::clone(&handles.mcp))
    }

    pub(crate) fn get_or_init_knowledge_mcp_admin(
        &self,
    ) -> Option<Arc<crate::tools::knowledge_mcp::KnowledgeMcpAdmin>> {
        self.get_or_init_knowledge_mcp()?;
        self.knowledge_mcp
            .get()
            .map(|handles| Arc::clone(&handles.admin))
    }

    /// Refreshes the in-memory provider health catalog after provider mutations.
    pub(crate) async fn sync_provider_health_catalog(&self) {
        if let Err(()) = crate::services::provider::health::sync_catalog_now(
            &self.provider_health,
            &self.config,
            self.database.as_deref(),
        )
        .await
        {
            tracing::warn!(
                event = "provider_health_catalog_refresh_failed",
                "Provider Health catalog refresh failed"
            );
        }
    }

    /// Knowledge is on when the config enables the vault, its sync or its MCP, or Knowledge MCP
    /// settings were saved before.
    pub(crate) fn wiki_wanted(&self) -> bool {
        self.config.wiki.enabled
            || self.wiki_sync.effective().enabled
            || self.config.wiki.mcp.enabled
            || crate::tools::knowledge_mcp::persisted_settings_exist(
                &self.config.orchestrator.store_dir,
            )
    }

    /// Opens the shared `Wiki` once, from `[wiki] vault_dir`. Blocking: call from
    /// `spawn_blocking` when on an async task.
    pub(crate) fn get_or_init_wiki(&self) -> Option<wiki::Wiki> {
        open_shared_wiki(
            &self.wiki,
            &self.wiki_open_lock,
            &self.config,
            &self.wiki_sync,
        )
    }

    /// The same open as [`Self::get_or_init_wiki`], for a service that opens the wiki only when
    /// it first needs it. Holds the shared cell, not the state.
    fn wiki_opener(&self) -> impl Fn() -> Option<wiki::Wiki> + Send + Sync + 'static {
        let (cell, lock, config, sync) = (
            Arc::clone(&self.wiki),
            Arc::clone(&self.wiki_open_lock),
            Arc::clone(&self.config),
            Arc::clone(&self.wiki_sync),
        );
        move || open_shared_wiki(&cell, &lock, &config, &sync)
    }

    pub(crate) fn load_backup_companion_settings(
        &self,
        scope: crate::database::backup::BackupScope,
    ) -> crate::database::backup::BackupCompanionSettings {
        if scope != crate::database::backup::BackupScope::Full {
            return Default::default();
        }
        let store_dir = &self.config.orchestrator.store_dir;
        let background_settings = std::fs::read_to_string(store_dir.join("agent_settings.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
        let knowledge_mcp_settings =
            std::fs::read_to_string(store_dir.join("knowledge_mcp_settings.json"))
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
        crate::database::backup::BackupCompanionSettings {
            background_settings,
            knowledge_mcp_settings,
        }
    }

    pub(crate) async fn apply_backup_import_outcome(
        &self,
        outcome: &mut crate::database::backup::BackupImportOutcome,
    ) {
        outcome.report.applied_background_settings = false;
        outcome.report.applied_knowledge_mcp_settings = false;
        // A backup can carry legacy gateway rows and refs. Move them the same way startup does,
        // and move the companion settings of the backup with the same refs.
        let ref_map = match self.database.as_deref() {
            Some(database) => super::startup::migrate_llm_gateway(database, &self.config)
                .await
                .map(|report| report.ref_map)
                .unwrap_or_default(),
            None => Default::default(),
        };
        if let Some(background) = outcome.companion_settings.background_settings.as_mut() {
            crate::database::llm_gateway_migration::rewrite_refs_in_json(background, &ref_map);
        }
        if outcome.effective_scope == crate::database::backup::BackupScope::Full {
            let store_dir = &self.config.orchestrator.store_dir;
            if let Some(ref bg_val) = outcome.companion_settings.background_settings
                && let Ok(parsed) = serde_json::from_value::<
                    crate::services::task_flow::PersistedBackgroundSettings,
                >(bg_val.clone())
                && crate::services::task_flow::save_persisted_settings(store_dir, &parsed).is_ok()
            {
                let _ = crate::services::task_flow::write_agent_prompts_with_skills_dir(
                    &self.config.orchestrator.prompts_dir,
                    &parsed,
                    self.config.orchestrator.skills_dir.as_deref(),
                );
                {
                    let mut guard = self
                        .admin_task_control
                        .lock()
                        .expect("admin_task_control mutex poisoned");
                    guard.background_enabled_override = parsed.enabled;
                    guard.background_settings = parsed;
                    guard.background_revision = guard.background_revision.saturating_add(1);
                }
                let _ = crate::services::task_flow::sync_orchestrator_from_state(self).await;
                outcome.report.applied_background_settings = true;
            }
            if let Some(ref kmcp_val) = outcome.companion_settings.knowledge_mcp_settings
                && kmcp_val.is_object()
            {
                let _ = std::fs::create_dir_all(store_dir);
                if let Ok(serialized) = serde_json::to_string_pretty(kmcp_val)
                    && std::fs::write(store_dir.join("knowledge_mcp_settings.json"), serialized)
                        .is_ok()
                {
                    if let Some(kmcp) = self.knowledge_mcp.get() {
                        kmcp.admin.reload_from_disk(&self.config.wiki.mcp);
                    }
                    outcome.report.applied_knowledge_mcp_settings = true;
                }
            }
        }
        let _ = self.llm_gateway_hub.reload_snapshot().await;
        self.web_assistant.invalidate();
        if let (Some(database), Some(prewarm)) = (&self.database, &self.provider_prewarm)
            && let Ok(selected) = database.selected_prewarm_templates().await
        {
            for (template_id,) in selected {
                prewarm.template(template_id).await;
            }
        }
    }

    /// Whether this process can accept a *new* Voice connection right now.
    ///
    /// This is the whole of readiness, and what it deliberately does not do is the point: it never
    /// resolves a Device, never runs full admission, never discovers or calls an External MCP
    /// server, and never reloads a provider model or a secret.  Those are per-session costs with
    /// per-session failure modes, and folding any of them in here would make an orchestrator's
    /// health check the most expensive thing the process does.
    ///
    /// The checks are, in order: the application lifecycle is still accepting work, startup and
    /// schema are authoritative, the runtimes the deployment requires are present, the admission
    /// resolver is operational, and the required database answers. The
    /// database question is one `SELECT 1` — the pool can still produce a connection and the file
    /// is still there — so a busy database or a degraded archive shows up here as reachable while
    /// an actually-unreachable one does not.
    pub async fn readiness(&self) -> Readiness {
        self.system_status().readiness().await
    }

    pub(crate) fn system_status(&self) -> crate::services::system_status::SystemStatus {
        let enrollment = &self.config.database.devices.enrollment;
        crate::services::system_status::SystemStatus {
            database: self.database.clone(),
            started_at: self.started_at,
            lifecycle: self.lifecycle.clone(),
            provider_runtime_manager: self.provider_runtime_manager.clone(),
            database_runtime_snapshot: self.database_runtime_snapshot.clone(),
            runtimes: self.runtimes.clone(),
            required_providers: self.config.provider_defaults.effective_bindings(),
            startup_complete: !(enrollment.enabled
                && enrollment.transport == crate::config::EnrollmentTransport::Websocket
                && self.enrollment_runtime.is_none()),
            managed_deployment: !self.deployment_snapshots.is_empty(),
        }
    }

    pub(crate) fn system_live(&self) -> Arc<crate::services::system::live::SystemLive> {
        Arc::clone(self.system_live.get_or_init(|| {
            Arc::new(crate::services::system::live::SystemLive::new(
                self.system_metrics.clone(),
                Arc::new(crate::services::system::live::SystemStatusAdapter(
                    self.system_status(),
                )),
                self.provider_health.clone(),
            ))
        }))
    }

    pub fn bound_vision_runtime(&self) -> Option<Arc<LlmRuntime>> {
        use crate::providers::LlmCapabilityTag;
        let resolve = |id: &str| -> Option<Arc<LlmRuntime>> {
            let runtime = self
                .provider_runtime_manager
                .as_ref()
                .and_then(|manager| manager.deployment_llm_runtime(id))
                .or_else(|| self.runtimes.llm(id).ok())?;
            runtime
                .provider()
                .supports_tag(LlmCapabilityTag::Vision)
                .then_some(runtime)
        };
        if let Some(runtime) = self
            .config
            .provider_defaults
            .vision
            .as_deref()
            .and_then(resolve)
        {
            return Some(runtime);
        }
        if let Some(runtime) = resolve(&self.config.provider_defaults.llm) {
            return Some(runtime);
        }
        if let Some(runtime) = self.config.effective_vision_llm_id().and_then(resolve) {
            return Some(runtime);
        }
        let mut keys: Vec<&str> = self.runtimes.llm.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys.into_iter().find_map(resolve)
    }

    /// Deterministic public-HTTP seam: it injects only the already-built Vision LLM runtime,
    /// leaving the unrelated Voice Session providers unavailable.
    pub fn with_vision_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::LlmProvider>,
        concurrency: usize,
        timeout: Duration,
    ) -> Self {
        let instance_id = instance_id.into();
        let config = Arc::make_mut(&mut self.config);
        config.vision.enabled = true;
        config.provider_defaults.vision = Some(instance_id.clone());
        Arc::make_mut(&mut self.runtimes).llm.insert(
            instance_id,
            Arc::new(LlmRuntime::new(provider, concurrency, timeout)),
        );
        self
    }

    /// Deterministic admission seam: registers one extra already-loaded LLM runtime under an
    /// explicit instance id so a stored Template can bind a runtime other than the server default.
    pub fn with_llm_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::LlmProvider>,
        concurrency: usize,
        timeout: Duration,
    ) -> Self {
        Arc::make_mut(&mut self.runtimes).llm.insert(
            instance_id.into(),
            Arc::new(LlmRuntime::new(provider, concurrency, timeout)),
        );
        self
    }

    /// Deterministic public-HTTP seam for Admin provider diagnostics. It installs an
    /// already-loaded LLM runtime and the immutable startup snapshot a database-backed provider
    /// test compares against; it never materializes a provider from an Admin request.
    pub fn with_database_llm_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::LlmProvider>,
        concurrency: usize,
        timeout: Duration,
        desired_revision: i64,
    ) -> Self {
        let instance_id = instance_id.into();
        let provider = match (
            self.llm_usage.as_ref(),
            crate::providers::config_catalog::ProviderRef::parse(&instance_id, Some("llm")),
        ) {
            (Some(ledger), Ok(provider_ref)) => crate::providers::llm::metered::meter_llm(
                provider,
                provider_ref,
                None,
                "test",
                &crate::providers::llm::metered::MeteringDeps::new(Arc::clone(ledger)),
            ),
            _ => provider,
        };
        Arc::make_mut(&mut self.runtimes).llm.insert(
            instance_id.clone(),
            Arc::new(LlmRuntime::new(provider, concurrency, timeout)),
        );
        self.database_runtime_snapshot = Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
            instance_id,
            crate::providers::DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: crate::providers::DatabaseRuntimeStatus::Loaded,
                failure: None,
            },
        )])));
        self.provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.runtimes),
                self.database_runtime_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.pilot_admission.clone()),
        );
        self
    }

    /// Deterministic public-HTTP seam for TTS diagnostics. The provider is already materialized
    /// before the router is built; no Admin request can load or reconfigure it.
    pub fn with_database_tts_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::TtsProvider>,
        worker_config: WorkerRuntimeConfig,
        desired_revision: i64,
    ) -> Self {
        let instance_id = instance_id.into();
        Arc::make_mut(&mut self.runtimes).tts.insert(
            instance_id.clone(),
            Arc::new(
                TtsWorkerRuntime::retained(provider, worker_config)
                    .expect("valid test worker runtime configuration"),
            ),
        );
        self.database_runtime_snapshot = Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
            instance_id,
            crate::providers::DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: crate::providers::DatabaseRuntimeStatus::Loaded,
                failure: None,
            },
        )])));
        self.provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.runtimes),
                self.database_runtime_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.pilot_admission.clone()),
        );
        self
    }

    /// Deterministic public-HTTP seam for ASR diagnostics. The provider is already materialized
    /// before the router is built; no Admin request can load or reconfigure it.
    pub fn with_database_asr_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::AsrProvider>,
        worker_config: WorkerRuntimeConfig,
        desired_revision: i64,
    ) -> Self {
        let instance_id = instance_id.into();
        Arc::make_mut(&mut self.runtimes).asr.insert(
            instance_id.clone(),
            Arc::new(
                AsrWorkerRuntime::on_demand(provider, worker_config)
                    .expect("valid test worker runtime configuration"),
            ),
        );
        self.database_runtime_snapshot = Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
            instance_id,
            crate::providers::DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: crate::providers::DatabaseRuntimeStatus::Loaded,
                failure: None,
            },
        )])));
        self.provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.runtimes),
                self.database_runtime_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.pilot_admission.clone()),
        );
        self
    }

    /// Deterministic public-HTTP seam for VAD diagnostics. The runtime exists before router
    /// construction; Admin only tests it and cannot configure or materialize it.
    pub fn with_database_vad_runtime_for_test(
        mut self,
        instance_id: impl Into<String>,
        provider: Arc<dyn crate::providers::VadProvider>,
        worker_config: WorkerRuntimeConfig,
        desired_revision: i64,
    ) -> Self {
        let instance_id = instance_id.into();
        let runtime = Arc::new(
            crate::workers::VadWorkerRuntime::on_demand(provider, worker_config)
                .expect("valid test worker runtime configuration"),
        );
        self.worker_supervisor.observe(runtime.supervised());
        Arc::make_mut(&mut self.runtimes).vad.insert(
            instance_id.clone(),
            LoadedVad {
                runtime,
                segmenter: crate::audio::VadSegmenterConfig::default(),
                pre_roll_samples: 0,
            },
        );
        self.database_runtime_snapshot = Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
            instance_id,
            crate::providers::DatabaseRuntimeState {
                provider_id: 0,
                desired_revision,
                status: crate::providers::DatabaseRuntimeStatus::Loaded,
                failure: None,
            },
        )])));
        self.provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.runtimes),
                self.database_runtime_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.pilot_admission.clone()),
        );
        self
    }

    /// Resolves the one Effective Session Profile this connection may use.  Database-backed
    /// admission is fail-closed: an unknown Device is denied and any resolution failure is coarse,
    /// so a broken intended configuration can never be masked by deployment defaults.
    ///
    /// External MCP is the one part that is fail-soft in V1: its snapshot resolves alongside the
    /// runtime and a server that cannot be reached, validated or budgeted simply contributes no
    /// tools, because an unavailable optional capability must never refuse a Voice Session.
    pub async fn resolve_session_profile(
        &self,
        device_id: &str,
    ) -> Result<EffectiveSessionProfile, SessionProfileAdmissionError> {
        let _admission_timer = self.provider_runtime_manager.as_ref().map(|manager| {
            manager
                .metrics()
                .timer(crate::services::provider_runtime::RuntimePhase::WsAdmission)
        });
        if !self.lifecycle.gate().is_open() {
            // The application has stopped accepting work.  This is checked here rather than only
            // at the WebSocket boundary so that no caller can start a database admission after
            // shutdown has begun, whatever route it took to reach this seam.
            return Err(SessionProfileAdmissionError::ShuttingDown);
        }
        let database = self
            .database
            .as_ref()
            .ok_or(SessionProfileAdmissionError::AdmissionUnavailable)?;
        let snapshot_timer = self.provider_runtime_manager.as_ref().map(|manager| {
            manager
                .metrics()
                .timer(crate::services::provider_runtime::RuntimePhase::Snapshot)
        });
        let graph = database
            .admit_device(device_id, &self.config.database.devices)
            .await
            .map_err(|error| match error {
                DeviceAdmissionError::Denied => SessionProfileAdmissionError::Denied,
                DeviceAdmissionError::Unavailable => {
                    SessionProfileAdmissionError::AdmissionUnavailable
                }
            })?;
        drop(snapshot_timer);
        let prepare = async {
            let _runtime_timer = self.provider_runtime_manager.as_ref().map(|manager| {
                manager
                    .metrics()
                    .timer(crate::services::provider_runtime::RuntimePhase::WsRuntime)
            });
            let profile = if let Some(manager) = &self.provider_runtime_manager {
                crate::session::resolve_managed_session_profile(
                    crate::session::ManagedSessionProfileInput {
                        device_db_id: graph.device_db_id,
                        template_override_id: graph.template_override_id,
                        agent_id: graph.agent.id,
                        agent_key: &graph.agent.key,
                        assignments: &graph.assignments,
                        config: &self.config,
                        manager,
                        deployment_snapshots: &self.deployment_snapshots,
                    },
                )
                .await
                .map_err(SessionProfileAdmissionError::Runtime)?
            } else {
                resolve_effective_session_profile_with_override(
                    graph.device_db_id,
                    graph.template_override_id,
                    graph.agent.id,
                    &graph.agent.key,
                    &graph.assignments,
                    &self.config,
                    &self.runtimes,
                )
                .map_err(|ProfileUnavailable| SessionProfileAdmissionError::ProfileUnavailable)?
            };
            self.prepare_server_default(profile).await
        };
        let discover = async {
            Ok::<_, SessionProfileAdmissionError>(self.resolve_external_mcp(graph.agent.id).await)
        };
        // Reject mandatory failures promptly; native attempts retain their manager-owned accounting.
        let (profile, external_mcp) = tokio::try_join!(prepare, discover)?;
        Ok(profile.with_external_mcp(external_mcp))
    }

    async fn prepare_server_default(
        &self,
        mut profile: EffectiveSessionProfile,
    ) -> Result<EffectiveSessionProfile, SessionProfileAdmissionError> {
        if !matches!(profile.source, crate::session::ProfileSource::ServerDefault)
            || self.deployment_snapshots.is_empty()
        {
            return Ok(profile);
        }
        let manager = self
            .provider_runtime_manager
            .as_ref()
            .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
        let deadline = manager.admission_deadline();
        let mut catalog = RuntimeCatalog::default();
        let mut leases = Vec::with_capacity(4);
        for (kind, key) in [
            ("vad", &profile.providers.vad),
            ("asr", &profile.providers.asr),
            ("llm", &profile.providers.llm),
            ("tts", &profile.providers.tts),
        ] {
            let snapshot = self
                .deployment_snapshots
                .iter()
                .find(|row| row.kind == kind && row.key == *key)
                .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
            let lease = manager
                .acquire_deployment_until(snapshot.clone(), deadline)
                .await
                .map_err(SessionProfileAdmissionError::Runtime)?;
            let resident = lease
                .runtimes()
                .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
            catalog.vad.extend(resident.vad);
            catalog.asr.extend(resident.asr);
            catalog.llm.extend(resident.llm);
            catalog.tts.extend(resident.tts);
            leases.push(lease);
        }
        profile.selected_runtimes = Some(
            catalog
                .resolve(&profile.providers)
                .map_err(|_| SessionProfileAdmissionError::ProfileUnavailable)?,
        );
        profile.switch_catalog.hold_runtime_leases(leases);
        Ok(profile)
    }

    /// The fresh External MCP snapshot for one Agent, or an empty one.
    ///
    /// The service owns External MCP rules; this application boundary keeps only the phase timer.
    async fn resolve_external_mcp(&self, agent_id: i64) -> SessionExternalMcp {
        let _timer = self.provider_runtime_manager.as_ref().map(|manager| {
            manager
                .metrics()
                .timer(crate::services::provider_runtime::RuntimePhase::WsExternalMcp)
        });
        match &self.external_mcp_admission {
            Some(admission) => admission.admit(agent_id).await,
            None => SessionExternalMcp::default(),
        }
    }

    /// Injects the bounded materializer seam before public router/WS admission begins.
    pub fn with_runtime_manager(
        mut self,
        manager: Arc<crate::services::provider_runtime::ProviderRuntimeManager>,
    ) -> Self {
        self.lifecycle.observe_provider_runtime(&manager);
        self.inference_api.attach_runtime(Arc::clone(&manager));
        // Cold materialization must admit atomically against active voice/enrollment work,
        // so the manager shares the one deployment-wide pilot envelope.
        manager.set_pilot_admission(self.pilot_admission.clone());
        self.provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.runtimes),
                self.database_runtime_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.pilot_admission.clone())
            .with_runtime_manager(Arc::clone(&manager)),
        );
        self.provider_prewarm = self.database.as_ref().and_then(|database| {
            crate::services::provider_prewarm::ProviderPrewarm::start(
                database.clone(),
                &manager,
                self.config.clone(),
            )
        });
        self.deployment_snapshots =
            crate::providers::config_catalog::deployment_snapshots(&self.config);
        self.provider_runtime_manager = Some(manager);
        self.provider_health = crate::services::provider::health::ProviderHealth::new(Arc::new(
            crate::services::provider::health::ProductionProber::new(
                Arc::clone(&self.config),
                self.database.clone(),
                Arc::clone(&self.secret_resolver),
                Arc::clone(&self.provider_build_context.gateway),
                self.provider_runtime_manager.clone(),
            ),
        ));
        self
    }

    pub fn new(config: AppConfig, loaded: LoadedProviders) -> Self {
        Self::new_with_database(config, loaded, None)
    }

    pub fn new_with_database(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
    ) -> Self {
        let lifecycle = RuntimeLifecycle::from_config(&config);
        Self::new_with_database_and_shutdown(config, loaded, database, lifecycle)
    }

    pub fn new_with_database_and_shutdown(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
        lifecycle: Arc<RuntimeLifecycle>,
    ) -> Self {
        Self::new_with_database_runtime_snapshot_and_shutdown(
            config, loaded, database, None, lifecycle,
        )
    }

    pub fn new_with_database_runtime_snapshot_and_shutdown(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
        database_runtime_snapshot: Option<DatabaseRuntimeSnapshot>,
        lifecycle: Arc<RuntimeLifecycle>,
    ) -> Self {
        Self::new_with_database_runtime_snapshot_resolver_and_shutdown(
            config,
            loaded,
            database,
            database_runtime_snapshot,
            Arc::new(EnvSecretResolver),
            lifecycle,
        )
    }

    pub fn new_with_database_runtime_snapshot_resolver_and_shutdown(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
        database_runtime_snapshot: Option<DatabaseRuntimeSnapshot>,
        secret_resolver: Arc<dyn SecretResolver>,
        lifecycle: Arc<RuntimeLifecycle>,
    ) -> Self {
        Self::new_with_database_runtime_snapshot_resolver_shutdown_and_usage(
            config,
            loaded,
            database,
            database_runtime_snapshot,
            secret_resolver,
            lifecycle,
            None,
        )
    }

    pub(crate) fn new_with_database_runtime_snapshot_resolver_shutdown_and_usage(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
        database_runtime_snapshot: Option<DatabaseRuntimeSnapshot>,
        secret_resolver: Arc<dyn SecretResolver>,
        lifecycle: Arc<RuntimeLifecycle>,
        usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    ) -> Self {
        let hub = crate::services::llm_gateway::LlmGatewayHub::new(
            database.as_ref().map(|db| db.pool().clone()),
            Arc::clone(&secret_resolver),
        );
        let hub = match database.as_ref() {
            Some(database) => hub.with_pin_source(Arc::new(
                crate::database::llm_gateway_migration::StoredPins::new(
                    database.pool().clone(),
                    config.orchestrator.store_dir.clone(),
                    super::startup::news_database_path(&config.database.url),
                ),
            )),
            None => hub,
        };
        let llm_gateway_hub = Arc::new(hub);
        Self::new_with_database_runtime_snapshot_resolver_usage_and_gateway(
            config,
            loaded,
            database,
            database_runtime_snapshot,
            secret_resolver,
            lifecycle,
            GatewayRuntimeDependencies {
                usage_ledger,
                hub: llm_gateway_hub,
            },
        )
    }

    pub(crate) fn new_with_database_runtime_snapshot_resolver_usage_and_gateway(
        config: AppConfig,
        loaded: LoadedProviders,
        database: Option<Database>,
        database_runtime_snapshot: Option<DatabaseRuntimeSnapshot>,
        secret_resolver: Arc<dyn SecretResolver>,
        lifecycle: Arc<RuntimeLifecycle>,
        gateway_runtime: GatewayRuntimeDependencies,
    ) -> Self {
        let GatewayRuntimeDependencies {
            usage_ledger,
            hub: llm_gateway_hub,
        } = gateway_runtime;
        let supervisor = Arc::new(WorkerSupervisor::start(
            loaded
                .runtimes
                .asr
                .values()
                .map(|asr| asr.supervised())
                .chain(
                    loaded
                        .runtimes
                        .vad
                        .values()
                        .map(|vad| vad.runtime.supervised()),
                ),
        ));
        // The gate lives in the lifecycle rather than in the manager, so a limiter refuses a permit
        // for exactly the same reason the WebSocket boundary refuses a connection.
        let external_mcp = shared_external_mcp(&config, lifecycle.gate());
        let external_mcp_admission = database.as_ref().and_then(|database| {
            external_mcp.as_ref().map(|manager| {
                ExternalMcpAdmission::new(
                    database.clone(),
                    Arc::clone(manager),
                    Arc::clone(&secret_resolver),
                )
            })
        });
        // The archive exists whenever the database does, even with capture off: retention keeps
        // running over whatever an earlier deployment already stored.
        let history = database.as_ref().map(|database| {
            Arc::new(HistoryArchive::start(
                database,
                &config.database.history,
                lifecycle.stopping().clone(),
            ))
        });
        let llm_usage = usage_ledger.or_else(|| {
            database.as_ref().map(|database| {
                Arc::new(crate::services::llm_usage::LlmUsageLedger::new(
                    database.clone(),
                ))
            })
        });
        let llm_usage_flush_worker = llm_usage
            .as_ref()
            .map(|ledger| Arc::new(ledger.start_flush_worker(lifecycle.stopping().clone())));
        if let Some(ledger) = &llm_usage {
            lifecycle.observe_llm_usage(ledger);
        }
        let enrollment_cleaner = database.as_ref().and_then(|database| {
            config.database.devices.enrollment.enabled.then(|| {
                Arc::new(EnrollmentCleaner::start(
                    database,
                    &config.database.devices.enrollment,
                    lifecycle.stopping().clone(),
                ))
            })
        });
        let config = Arc::new(config);
        let runtimes = Arc::new(loaded.runtimes);
        let database_runtime_snapshot = database_runtime_snapshot.map(Arc::new);
        let pilot_admission =
            crate::session::pilot::PilotAdmission::new(config.deployment.speaker_pilot);
        let provider_diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&runtimes),
                database_runtime_snapshot.clone(),
                database.as_ref().cloned().map(Arc::new),
                ProviderDiagnosticLimiter::new(config.api.provider_tests.max_concurrency),
                Duration::from_millis(config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&config))
            .with_pilot_admission(pilot_admission.clone()),
        );
        let notification_hub = database.as_ref().map(|database| {
            crate::services::notification_hub::NotificationHub::with_default_adapters(
                database.clone(),
                Arc::clone(&secret_resolver),
            )
        });
        let provider_build_context = Arc::new(crate::providers::ProviderBuildContext::from_hub(
            &llm_gateway_hub,
        ));
        let inference_api = Arc::new(crate::services::inference_api::InferenceApi::new(
            database.clone(),
            lifecycle.stopping().clone(),
        ));
        lifecycle.observe_inference_api(&inference_api);
        let provider_health = crate::services::provider::health::ProviderHealth::new(Arc::new(
            crate::services::provider::health::ProductionProber::new(
                Arc::clone(&config),
                database.clone().map(Arc::new),
                Arc::clone(&secret_resolver),
                Arc::clone(&llm_gateway_hub.leases()),
                None,
            ),
        ));
        let admin_auth = Arc::new(super::admin::auth::AdminAuthState::from_config(&config));
        let presence_store: Arc<dyn crate::services::device::presence::PresenceStore> =
            match database.as_ref() {
                Some(database) => Arc::new(
                    crate::services::device::presence::SqlitePresenceStore::new(database.clone()),
                ),
                None => {
                    Arc::new(crate::services::device::presence::InMemoryPresenceStore::default())
                }
            };
        let device_presence = Arc::new(crate::services::device::presence::DevicePresence::new(
            presence_store,
            Arc::new(crate::services::device::presence::SystemPresenceClock),
            Duration::from_millis(
                u64::from(config.device_push.presence_interval_seconds).saturating_mul(1_000),
            ),
        ));
        let state = Self {
            wiki: Arc::new(std::sync::OnceLock::new()),
            wiki_open_lock: Arc::new(std::sync::Mutex::new(())),
            wiki_sync_service: Arc::new(std::sync::OnceLock::new()),
            wiki_sync: Arc::new(super::wiki_sync::WikiSyncControl::new(
                &config.wiki.sync,
                &super::wiki_sync::sync_dir(&config.wiki.vault_dir),
            )),
            knowledge_event_hub: Arc::new(super::admin::knowledge::events::KnowledgeEventHub::new()),
            knowledge_write_gate: Arc::new(super::KnowledgeWriteGate::default()),
            memory_core: None,
            orchestrator: None,
            model_gateway: None,
            news: None,
            autoflow_notify: None,
            autoflow: None,
            admin_task_control: Arc::new(std::sync::Mutex::new(AdminTaskControlState::default())),
            wiki_chat_admission: Arc::new(tokio::sync::Semaphore::new(2)),
            skill_write_lock: Arc::new(tokio::sync::Mutex::new(())),
            started_at: Instant::now(),
            active_device_sessions: Arc::new(Default::default()),
            device_presence,
            background_started: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            llm_gateway_hub,
            inference_api,
            provider_build_context,
            provider_health,
            llm_usage,
            _llm_usage_flush_worker: llm_usage_flush_worker,
            notification_hub,
            crawl_service: Arc::new(std::sync::OnceLock::new()),
            device_push: crate::services::device_push::DevicePush::from_config(&config.device_push)
                .map(Arc::new),
            system_mcp: None,
            knowledge_mcp: Arc::new(std::sync::OnceLock::new()),
            system_metrics: Arc::new(crate::services::system_metrics::SystemMetrics::new()),
            system_live: Arc::new(std::sync::OnceLock::new()),
            system_logs: crate::services::system_logs::SystemLogHub::global(),
            web_assistant: Arc::new(Default::default()),
            admin_auth,
            runtime_id: format!("vela-server-{}", uuid::Uuid::new_v4()),
            deployment_snapshots: Vec::new(),
            provider_prewarm: None,
            active_turn_limiter: Arc::new(ActiveTurnLimiter::new(config.limits.max_active_turns)),
            pilot_admission,
            config,
            providers: Arc::new(loaded.providers),
            runtimes,
            speaker_runtime: None,
            provider_runtime_manager: None,
            provider_diagnostics,
            worker_supervisor: supervisor,
            database: database.map(Arc::new),
            database_runtime_snapshot,
            secret_resolver,
            external_mcp,
            external_mcp_admission,
            history,
            enrollment_cleaner,
            enrollment_runtime: None,
            lifecycle,
            writer_outcome_probe: None,
        };
        // The archive that owns the writer was only just built, so this is the first moment the
        // shutdown sequence can observe whether there is anything left to flush.  A deployment
        // with capture off registers nothing and its shutdown waits for nothing.
        if let Some(metrics) = state.history_metrics() {
            state.lifecycle.observe_history_writer(metrics);
        }
        state
    }

    pub fn with_system_logs(
        mut self,
        system_logs: Arc<crate::services::system_logs::SystemLogHub>,
    ) -> Self {
        self.system_logs = system_logs;
        self
    }

    /// Binds one admitted connection's Persistent Transcript capture, or `None`.
    ///
    /// Two things decide it, and neither is a query.  The writer exists only when the deployment
    /// opted in, so asking for it *is* the capture policy rather than a second copy of it.  An
    /// admission identity has to exist too: an archive row belongs to the admitted Device and Agent,
    /// and a session admitted without the database has neither.  Deciding both here keeps the
    /// WebSocket boundary from knowing either.
    pub fn transcript_capture(
        &self,
        session_id: &str,
        profile: &EffectiveSessionProfile,
    ) -> Option<TranscriptCapture> {
        TranscriptCapture::new(
            self.history_writer()?,
            session_id,
            profile.device_db_id,
            profile.agent_id,
        )
    }

    /// The archival writer this process owns, or `None`.
    ///
    /// `None` covers capture being off or incomplete injected state. A session that cannot
    /// be handed a writer has no way to enqueue a record, which is the whole boundary.
    pub fn history_writer(&self) -> Option<&HistoryWriter> {
        self.history.as_ref().and_then(|archive| archive.writer())
    }

    /// The archival writer's bounded counters, or `None` when there is no writer to count for.  An
    /// operator or a test reads the archive's behaviour through these; nothing else about the
    /// writer is observable.
    pub fn history_metrics(&self) -> Option<Arc<HistoryWriterMetrics>> {
        Some(Arc::clone(self.history_writer()?.metrics()))
    }

    /// Installs the test-only writer outcome probe; see [`WriterOutcomeProbe`].
    pub fn with_writer_outcome_probe(mut self, probe: Arc<dyn WriterOutcomeProbe>) -> Self {
        self.writer_outcome_probe = Some(probe);
        self
    }

    /// Test-only: holds Web Assistant credential publication exactly as a System save does, so a
    /// test can prove which admissions wait on it.
    #[doc(hidden)]
    pub async fn hold_web_assistant_publication_for_test(
        &self,
    ) -> tokio::sync::RwLockWriteGuard<'_, ()> {
        self.web_assistant.publication.write().await
    }

    pub fn with_notification_hub(
        mut self,
        hub: Arc<crate::services::notification_hub::NotificationHub>,
    ) -> Self {
        self.notification_hub = Some(hub);
        self
    }

    /// Compatibility constructor for deterministic test routers. Production uses `new`.
    pub fn from_provider_set(config: AppConfig, providers: Arc<ProviderSet>) -> Self {
        Self::from_provider_set_with_database(config, providers, None)
    }

    pub fn from_provider_set_with_database(
        config: AppConfig,
        providers: Arc<ProviderSet>,
        database: Option<Database>,
    ) -> Self {
        let lifecycle = RuntimeLifecycle::from_config(&config);
        Self::from_provider_set_with_database_and_shutdown(config, providers, database, lifecycle)
    }

    pub fn from_provider_set_with_database_and_shutdown(
        config: AppConfig,
        providers: Arc<ProviderSet>,
        database: Option<Database>,
        lifecycle: Arc<RuntimeLifecycle>,
    ) -> Self {
        Self::from_provider_set_with_database_resolver_and_shutdown(
            config,
            providers,
            database,
            Arc::new(EnvSecretResolver),
            lifecycle,
        )
    }

    /// Same seam for deployments that own secret resolution.  External MCP resolves its
    /// credentials through this same abstraction, so a deployment that swaps the resolver changes
    /// provider and MCP credentials together rather than one without the other.
    pub fn from_provider_set_with_database_resolver_and_shutdown(
        config: AppConfig,
        providers: Arc<ProviderSet>,
        database: Option<Database>,
        secret_resolver: Arc<dyn SecretResolver>,
        lifecycle: Arc<RuntimeLifecycle>,
    ) -> Self {
        let (config, loaded) = loaded_from_provider_set(config, &providers)
            .expect("test provider set must use a valid worker runtime configuration");
        Self::new_with_database_runtime_snapshot_resolver_and_shutdown(
            config,
            loaded,
            database,
            None,
            secret_resolver,
            lifecycle,
        )
    }
}

/// Bounded admission failure.  The reason stays internal; the client only sees the coarse class.
/// The two unavailable classes stay distinct because the integration guide names them as separate
/// internal diagnostics: a broken database versus an unresolvable Agent profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SessionProfileAdmissionError {
    #[error(transparent)]
    Runtime(crate::services::provider_runtime::RuntimeError),
    #[error("device_not_admitted")]
    Denied,
    #[error("device_resolution_failed")]
    AdmissionUnavailable,
    #[error("agent_profile_resolution_failed")]
    ProfileUnavailable,
    /// The application is shutting down and is no longer admitting anybody.  A session that was
    /// already admitted keeps running; only a *new* one is refused, which is why this is its own
    /// class rather than a database failure a client could retry through.
    #[error("server_is_shutting_down")]
    ShuttingDown,
}

/// Builds the one process-wide External MCP transport and call limiter.
///
/// External MCP is optional in V1, so a transport that cannot be built degrades to "no External
/// MCP tools" instead of failing a startup that has nothing else to do with the failure.  The
/// reason is logged; the destination and its configuration are not.
///
/// The limiter carries the application admission gate: once shutdown has begun it refuses a new
/// outbound permit, so a Tool-round work item that was queued before the gate closed still cannot
/// put a request on the network afterwards.
fn shared_external_mcp(
    config: &AppConfig,
    gate: &Arc<AdmissionGate>,
) -> Option<Arc<ExternalMcpManager>> {
    match ExternalMcpManager::new_with_telemetry_and_gate(
        &config.mcp.external,
        Arc::new(TracingTelemetry),
        Arc::clone(gate),
    ) {
        Ok(manager) => Some(Arc::new(manager.with_probe_limits(
            config.api.mcp_tests.max_concurrency,
            Duration::from_millis(config.api.mcp_tests.timeout_ms),
        ))),
        Err(error) => {
            tracing::warn!(
                event = "external_mcp_transport_unavailable",
                reason = %error,
                "The shared External MCP transport could not be built; every bound server stays unavailable"
            );
            None
        }
    }
}

/// Publishes an injected ProviderSet as already-loaded runtime under the single `test` instance
/// id.  Deterministic routers use it so no model is ever prepared in a test process.
pub(super) fn loaded_from_provider_set(
    mut config: AppConfig,
    providers: &ProviderSet,
) -> Result<(AppConfig, LoadedProviders), WorkerRuntimeConstructionError> {
    let id = "test".to_owned();
    config.provider_defaults.vad = id.clone();
    config.provider_defaults.asr = id.clone();
    config.provider_defaults.llm = id.clone();
    config.provider_defaults.tts = id.clone();
    config
        .providers
        .vad
        .instances
        .entry(id.clone())
        .or_insert_with(|| VadInstanceConfig::SileroOnnx(SileroOnnxConfig::default()));
    let vad = providers.vad_provider();
    let asr = providers.asr_provider();
    let llm = providers.llm_provider();
    let tts = providers.tts_provider();
    let capacity = crate::providers::capacity::CapacityPlan::new(&config);
    let vad_runtime = Arc::new(VadWorkerRuntime::on_demand(
        Arc::clone(&vad),
        capacity.worker(WorkerPool::Vad, None),
    )?);
    let asr_runtime = Arc::new(AsrWorkerRuntime::on_demand(
        Arc::clone(&asr),
        capacity.worker(WorkerPool::Asr, None),
    )?);
    let llm_runtime = Arc::new(LlmRuntime::new(
        Arc::clone(&llm),
        capacity.logical(crate::providers::capacity::CapacityKind::Llm),
        Duration::from_millis(60_000),
    ));
    let tts_runtime = Arc::new(TtsWorkerRuntime::retained(
        Arc::clone(&tts),
        capacity.worker(WorkerPool::Tts, None),
    )?);
    let (segmenter, pre_roll) = crate::providers::vad_timing(&config.providers.vad.instances[&id]);
    Ok((
        config,
        LoadedProviders {
            providers: ProviderCatalog {
                vad: HashMap::from([(id.clone(), vad)]),
                asr: HashMap::from([(id.clone(), asr)]),
                llm: HashMap::from([(id.clone(), llm)]),
                tts: HashMap::from([(id.clone(), tts)]),
            },
            runtimes: RuntimeCatalog {
                speaker: HashMap::new(),
                vad: HashMap::from([(
                    id.clone(),
                    crate::providers::LoadedVad {
                        runtime: vad_runtime,
                        segmenter,
                        pre_roll_samples: pre_roll,
                    },
                )]),
                asr: HashMap::from([(id.clone(), asr_runtime)]),
                llm: HashMap::from([(id.clone(), llm_runtime)]),
                tts: HashMap::from([(id, tts_runtime)]),
            },
        },
    ))
}

#[derive(Debug, thiserror::Error)]
pub(super) enum WorkerRuntimeConstructionError {
    #[error(transparent)]
    Asr(#[from] crate::workers::AsrWorkerError),
    #[error(transparent)]
    Vad(#[from] crate::workers::VadWorkerError),
    #[error(transparent)]
    Tts(#[from] crate::workers::TtsWorkerError),
}
