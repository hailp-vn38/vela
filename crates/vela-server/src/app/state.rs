use crate::{
    config::AppConfig,
    database::{
        Database, DeviceAdmissionError, EnrollmentCleaner,
        history::{HistoryArchive, HistoryWriter, HistoryWriterMetrics, TranscriptCapture},
        secrets::{EnvSecretResolver, SecretResolver},
    },
    lifecycle::{AdmissionGate, Readiness, RuntimeLifecycle},
    providers::capacity::WorkerPool,
    providers::{
        DatabaseRuntimeSnapshot, LoadedProviders, LoadedVad, ProviderCatalog, ProviderSet,
        RuntimeCatalog,
    },
    services::{
        provider_diagnostic::{ProviderDiagnosticLimiter, ProviderDiagnosticService},
        task_flow::{BackgroundTasks, TaskFlowContext},
    },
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
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

mod domains;
mod knowledge;

pub use domains::{DeviceServices, ModelProviders, SystemServices, VoiceServices};
pub(crate) use knowledge::KnowledgeState;

/// Application-owned state. Production sessions resolve a fixed runtime snapshot from catalogs.
pub(crate) struct GatewayRuntimeDependencies {
    pub usage_ledger: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    pub hub: Arc<llm_gateway::LlmGatewayHub>,
}

#[derive(Clone)]
pub struct AppState {
    pub(crate) knowledge: KnowledgeState,
    /// `None` when `[memory]` is off or the vault could not open; the server runs either way.
    pub memory_core: Option<Arc<crate::services::memory::MemoryCore>>,
    pub background: BackgroundTasks,
    pub(crate) news: Option<news::News>,
    pub system: SystemServices,
    pub devices: DeviceServices,
    /// Set by `app::start_background`: every long-lived task belongs to state at most once.
    pub(crate) background_started: Arc<std::sync::atomic::AtomicBool>,
    pub llm_gateway_hub: Arc<llm_gateway::LlmGatewayHub>,
    pub(crate) inference_api: Arc<crate::services::inference_api::InferenceApi>,
    pub model_providers: ModelProviders,
    pub notification_hub: Option<Arc<crate::services::notification_hub::NotificationHub>>,
    /// Crawl execution admission, storage and the optional wiki publisher share one lifetime.
    pub(crate) crawl_service: Arc<std::sync::OnceLock<Arc<crate::services::crawl::CrawlService>>>,
    pub(crate) web_assistant: Arc<super::assistant::WebAssistantAuth>,
    /// Admin Password login status mirrored in memory for the Admin token check.
    pub(crate) admin_auth: Arc<super::admin::auth::AdminAuthState>,
    /// The config this process started with; see [`AppState::live_config`].
    pub config: Arc<AppConfig>,
    pub voice: VoiceServices,
    /// Required for a ready application. None represents incomplete injected state and fails closed.
    pub database: Option<Arc<Database>>,
    pub secret_resolver: Arc<dyn SecretResolver>,
    /// Application-owned External MCP resolution: one shared transport and one process-global
    /// per-server call limiter for every session.  `None` only when the shared transport could
    /// not be built, which leaves every bound server fail-soft unavailable.
    pub external_mcp: Option<Arc<ExternalMcpManager>>,
    /// Database-side, fail-soft External MCP admission. `None` when the database or the shared
    /// External MCP transport is unavailable.
    pub(crate) external_mcp_admission: Option<ExternalMcpAdmission>,
    /// The application-owned lifecycle: one admission/work gate, the drain registry, and the
    /// ordered shutdown that uses them.  A session holds nothing of it but its own registration.
    pub lifecycle: Arc<RuntimeLifecycle>,
}

impl AppState {
    /// The handles `services::task_flow` works with.
    pub(crate) fn task_flow(&self) -> TaskFlowContext {
        TaskFlowContext {
            config: Arc::clone(&self.config),
            database: self.database.clone(),
            secret_resolver: Arc::clone(&self.secret_resolver),
            runtimes: Arc::clone(&self.model_providers.runtimes),
            runtime_manager: self.model_providers.runtime_manager.clone(),
            background: self.background.clone(),
        }
    }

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
        if let Some(existing) = self.knowledge.mcp.get() {
            return Some(Arc::clone(&existing.mcp));
        }
        let wiki = self.get_or_init_wiki()?;
        let built = crate::tools::knowledge_mcp::KnowledgeMcp::from_config_pair(
            wiki,
            Arc::clone(&self.knowledge.write_gate),
            self.background.autoflow_notify.clone(),
            &self.config.wiki.mcp,
            Some(self.config.orchestrator.store_dir.as_path()),
        );
        let _ = self.knowledge.mcp.set(built);
        self.knowledge
            .mcp
            .get()
            .map(|handles| Arc::clone(&handles.mcp))
    }

    pub(crate) fn get_or_init_knowledge_mcp_admin(
        &self,
    ) -> Option<Arc<crate::tools::knowledge_mcp::KnowledgeMcpAdmin>> {
        self.get_or_init_knowledge_mcp()?;
        self.knowledge
            .mcp
            .get()
            .map(|handles| Arc::clone(&handles.admin))
    }

    /// Refreshes the in-memory provider health catalog after provider mutations.
    pub(crate) async fn sync_provider_health_catalog(&self) {
        if let Err(()) = crate::services::provider::health::sync_catalog_now(
            &self.model_providers.health,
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
            || self.knowledge.sync.effective().enabled
            || self.config.wiki.mcp.enabled
            || crate::tools::knowledge_mcp::persisted_settings_exist(
                &self.config.orchestrator.store_dir,
            )
    }

    /// Opens the shared `Wiki` once, from `[wiki] vault_dir`. Blocking: call from
    /// `spawn_blocking` when on an async task.
    pub(crate) fn get_or_init_wiki(&self) -> Option<wiki::Wiki> {
        self.knowledge.open_wiki(&self.config)
    }

    /// The same open as [`Self::get_or_init_wiki`], for a service that opens the wiki only when
    /// it first needs it. Holds the vault handles, not the state.
    fn wiki_opener(&self) -> impl Fn() -> Option<wiki::Wiki> + Send + Sync + 'static {
        let (knowledge, config) = (self.knowledge.clone(), Arc::clone(&self.config));
        move || knowledge.open_wiki(&config)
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

    /// The config new sessions and requests use: `config` with the System settings saved since.
    pub(crate) fn live_config(&self) -> Arc<AppConfig> {
        self.system.settings.live_config(&self.config)
    }

    pub(crate) fn system_status(&self) -> crate::services::system_status::SystemStatus {
        let config = self.live_config();
        let enrollment = &config.database.devices.enrollment;
        crate::services::system_status::SystemStatus {
            database: self.database.clone(),
            started_at: self.system.started_at,
            lifecycle: self.lifecycle.clone(),
            provider_runtime_manager: self.model_providers.runtime_manager.clone(),
            session_metrics: self.voice.session_metrics.clone(),
            database_runtime_snapshot: self.model_providers.database_snapshot.clone(),
            runtimes: self.model_providers.runtimes.clone(),
            required_providers: self.model_providers.fallback_defaults.clone(),
            startup_complete: !(enrollment.enabled
                && enrollment.transport == crate::config::EnrollmentTransport::Websocket
                && self.devices.enrollment_runtime.get().is_none()),
        }
    }

    pub(crate) fn system_live(&self) -> Arc<crate::services::system::live::SystemLive> {
        Arc::clone(self.system.live.get_or_init(|| {
            Arc::new(crate::services::system::live::SystemLive::new(
                self.system.metrics.clone(),
                Arc::new(crate::services::system::live::SystemStatusAdapter(
                    self.system_status(),
                )),
                self.model_providers.health.clone(),
            ))
        }))
    }

    /// The first loaded LLM runtime, by key, that carries the `vision` capability tag.
    pub fn bound_vision_runtime(&self) -> Option<Arc<LlmRuntime>> {
        use crate::providers::LlmCapabilityTag;
        let mut keys: Vec<&str> = self
            .model_providers
            .runtimes
            .llm
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys.into_iter().find_map(|id| {
            let runtime = self.model_providers.runtimes.llm(id).ok()?;
            runtime
                .provider()
                .supports_tag(LlmCapabilityTag::Vision)
                .then_some(runtime)
        })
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
        Arc::make_mut(&mut self.model_providers.runtimes)
            .llm
            .insert(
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
        Arc::make_mut(&mut self.model_providers.runtimes)
            .llm
            .insert(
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
            self.model_providers.llm_usage.as_ref(),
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
        Arc::make_mut(&mut self.model_providers.runtimes)
            .llm
            .insert(
                instance_id.clone(),
                Arc::new(LlmRuntime::new(provider, concurrency, timeout)),
            );
        self.model_providers.database_snapshot =
            Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
                instance_id,
                crate::providers::DatabaseRuntimeState {
                    provider_id: 0,
                    desired_revision,
                    status: crate::providers::DatabaseRuntimeStatus::Loaded,
                    failure: None,
                },
            )])));
        self.model_providers.diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.model_providers.runtimes),
                self.model_providers.database_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.voice.pilot_admission.clone()),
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
        Arc::make_mut(&mut self.model_providers.runtimes)
            .tts
            .insert(
                instance_id.clone(),
                Arc::new(
                    TtsWorkerRuntime::retained(provider, worker_config)
                        .expect("valid test worker runtime configuration"),
                ),
            );
        self.model_providers.database_snapshot =
            Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
                instance_id,
                crate::providers::DatabaseRuntimeState {
                    provider_id: 0,
                    desired_revision,
                    status: crate::providers::DatabaseRuntimeStatus::Loaded,
                    failure: None,
                },
            )])));
        self.model_providers.diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.model_providers.runtimes),
                self.model_providers.database_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.voice.pilot_admission.clone()),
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
        Arc::make_mut(&mut self.model_providers.runtimes)
            .asr
            .insert(
                instance_id.clone(),
                Arc::new(
                    AsrWorkerRuntime::on_demand(provider, worker_config)
                        .expect("valid test worker runtime configuration"),
                ),
            );
        self.model_providers.database_snapshot =
            Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
                instance_id,
                crate::providers::DatabaseRuntimeState {
                    provider_id: 0,
                    desired_revision,
                    status: crate::providers::DatabaseRuntimeStatus::Loaded,
                    failure: None,
                },
            )])));
        self.model_providers.diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.model_providers.runtimes),
                self.model_providers.database_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.voice.pilot_admission.clone()),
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
        self.voice.worker_supervisor.observe(runtime.supervised());
        Arc::make_mut(&mut self.model_providers.runtimes)
            .vad
            .insert(
                instance_id.clone(),
                LoadedVad {
                    runtime,
                    segmenter: crate::audio::VadSegmenterConfig::default(),
                    pre_roll_samples: 0,
                },
            );
        self.model_providers.database_snapshot =
            Some(Arc::new(DatabaseRuntimeSnapshot::from_states([(
                instance_id,
                crate::providers::DatabaseRuntimeState {
                    provider_id: 0,
                    desired_revision,
                    status: crate::providers::DatabaseRuntimeStatus::Loaded,
                    failure: None,
                },
            )])));
        self.model_providers.diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.model_providers.runtimes),
                self.model_providers.database_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.voice.pilot_admission.clone()),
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
        let _admission_timer = self
            .voice
            .session_metrics
            .timer(crate::session::SessionStage::WsAdmission);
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
        let snapshot_timer = self
            .voice
            .session_metrics
            .timer(crate::session::SessionStage::Snapshot);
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
            let _runtime_timer = self
                .voice
                .session_metrics
                .timer(crate::session::SessionStage::WsRuntime);
            let profile = if let Some(manager) = &self.model_providers.runtime_manager {
                crate::session::resolve_managed_session_profile(
                    crate::session::ManagedSessionProfileInput {
                        device_db_id: graph.device_db_id,
                        template_override_id: graph.template_override_id,
                        agent_id: graph.agent.id,
                        agent_key: &graph.agent.key,
                        assignments: &graph.assignments,
                        config: &self.config,
                        manager,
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
                    &self.model_providers.runtimes,
                    &self.session_defaults(&graph.server_defaults),
                )
                .map_err(|ProfileUnavailable| SessionProfileAdmissionError::ProfileUnavailable)?
            };
            self.prepare_server_default(profile, &graph.server_defaults)
                .await
        };
        let discover = async {
            Ok::<_, SessionProfileAdmissionError>(self.resolve_external_mcp(graph.agent.id).await)
        };
        // Reject mandatory failures promptly; native attempts retain their manager-owned accounting.
        let (profile, external_mcp) = tokio::try_join!(prepare, discover)?;
        Ok(profile.with_external_mcp(external_mcp))
    }

    /// The fallback defaults with each stored server default in place of its type.
    fn session_defaults(
        &self,
        stored: &[crate::database::admission::AdmittedProviderBinding],
    ) -> crate::config::EffectiveProviderBindings {
        let mut defaults = self.model_providers.fallback_defaults.clone();
        for binding in stored {
            let Some((key, _)) = server_default_slot(binding) else {
                continue;
            };
            match binding.provider_type.as_str() {
                "vad" => defaults.vad = key,
                "asr" => defaults.asr = key,
                "llm" => defaults.llm = key,
                "tts" => defaults.tts = key,
                _ => {}
            }
        }
        defaults
    }

    async fn prepare_server_default(
        &self,
        mut profile: EffectiveSessionProfile,
        defaults: &[crate::database::admission::AdmittedProviderBinding],
    ) -> Result<EffectiveSessionProfile, SessionProfileAdmissionError> {
        // Without a runtime manager the providers are already loaded and resolved by key.
        if !matches!(profile.source, crate::session::ProfileSource::ServerDefault)
            || defaults.is_empty()
            || self.model_providers.runtime_manager.is_none()
        {
            return Ok(profile);
        }
        let mut stored = Vec::with_capacity(defaults.len());
        for binding in defaults {
            let (key, snapshot) = server_default_slot(binding)
                .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
            let slot = match binding.provider_type.as_str() {
                "vad" => &mut profile.providers.vad,
                "asr" => &mut profile.providers.asr,
                "llm" => &mut profile.providers.llm,
                "tts" => &mut profile.providers.tts,
                _ => continue,
            };
            slot.clone_from(&key);
            stored.push((binding.provider_type.as_str(), snapshot));
        }
        let manager = self
            .model_providers
            .runtime_manager
            .as_ref()
            .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
        // Every type needs a stored default: the database is the only source of providers.
        let snapshots = ["vad", "asr", "llm", "tts"]
            .into_iter()
            .map(|kind| {
                stored
                    .iter()
                    .find(|(slot, _)| *slot == kind)
                    .map(|(_, snapshot)| Arc::clone(snapshot))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(SessionProfileAdmissionError::ProfileUnavailable)?;
        let (runtimes, leases) = crate::session::acquire_agent_runtimes(
            manager,
            &snapshots,
            &profile.providers,
            manager.admission_deadline(),
        )
        .await
        .map_err(SessionProfileAdmissionError::Runtime)?;
        profile.selected_runtimes = Some(runtimes);
        profile.switch_catalog.hold_runtime_leases(leases);
        Ok(profile)
    }

    /// The fresh External MCP snapshot for one Agent, or an empty one.
    ///
    /// The service owns External MCP rules; this application boundary keeps only the phase timer.
    async fn resolve_external_mcp(&self, agent_id: i64) -> SessionExternalMcp {
        let _timer = self
            .voice
            .session_metrics
            .timer(crate::session::SessionStage::WsExternalMcp);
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
        self.model_providers.diagnostics = Arc::new(
            ProviderDiagnosticService::new(
                Arc::clone(&self.model_providers.runtimes),
                self.model_providers.database_snapshot.clone(),
                self.database.clone(),
                ProviderDiagnosticLimiter::new(self.config.api.provider_tests.max_concurrency),
                Duration::from_millis(self.config.api.provider_tests.timeout_ms),
            )
            .with_config(Arc::clone(&self.config))
            .with_pilot_admission(self.voice.pilot_admission.clone())
            .with_runtime_manager(Arc::clone(&manager)),
        );
        self.model_providers.prewarm = self.database.as_ref().and_then(|database| {
            crate::services::provider_prewarm::ProviderPrewarm::start(database.clone(), &manager)
        });
        self.model_providers.runtime_manager = Some(manager);
        self.model_providers.health = crate::services::provider::health::ProviderHealth::new(
            Arc::new(crate::services::provider::health::ProductionProber::new(
                self.database.clone(),
                Arc::clone(&self.secret_resolver),
                self.model_providers.runtime_manager.clone(),
                self.llm_gateway_hub.leases(),
            )),
        );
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
        let llm_gateway_hub = Arc::new(super::gateway_wiring::llm_gateway_hub(
            database.as_ref(),
            &secret_resolver,
            &config,
        ));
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
        // Runs with enrollment off too: it can be turned on from the Admin web at any time.
        let enrollment_cleaner = database.as_ref().map(|database| {
            Arc::new(EnrollmentCleaner::start(
                database,
                &config.database.devices.enrollment,
                lifecycle.stopping().clone(),
            ))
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
                database.clone().map(Arc::new),
                Arc::clone(&secret_resolver),
                None,
                llm_gateway_hub.leases(),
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
            knowledge: KnowledgeState {
                wiki: Arc::new(std::sync::OnceLock::new()),
                wiki_open_lock: Arc::new(std::sync::Mutex::new(())),
                sync_service: Arc::new(std::sync::OnceLock::new()),
                sync: Arc::new(super::wiki_sync::WikiSyncControl::new(
                    &config.wiki.sync,
                    &super::wiki_sync::sync_dir(&config.wiki.vault_dir),
                )),
                event_hub: Arc::new(super::admin::knowledge::events::KnowledgeEventHub::new()),
                write_gate: Arc::new(super::KnowledgeWriteGate::default()),
                mcp: Arc::new(std::sync::OnceLock::new()),
                chat_admission: Arc::new(tokio::sync::Semaphore::new(2)),
            },
            memory_core: None,
            background: BackgroundTasks {
                orchestrator: None,
                model_gateway: None,
                autoflow_notify: None,
                autoflow: None,
                control: Arc::new(std::sync::Mutex::new(
                    crate::services::task_flow::BackgroundControl::default(),
                )),
                skill_write_lock: Arc::new(tokio::sync::Mutex::new(())),
            },
            news: None,
            system: SystemServices {
                started_at: Instant::now(),
                runtime_id: format!("vela-server-{}", uuid::Uuid::new_v4()),
                metrics: Arc::new(crate::services::system_metrics::SystemMetrics::new()),
                live: Arc::new(std::sync::OnceLock::new()),
                logs: crate::services::system_logs::SystemLogHub::global(),
                settings: Arc::default(),
                mcp: None,
            },
            devices: DeviceServices {
                active_sessions: Arc::new(Default::default()),
                presence: device_presence,
                push: crate::services::device_push::DevicePush::from_config(&config.device_push)
                    .map(Arc::new),
                enrollment_cleaner,
                firmware: None,
                enrollment_runtime: Arc::default(),
            },
            background_started: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            llm_gateway_hub,
            inference_api,
            model_providers: ModelProviders {
                catalog: Arc::new(loaded.providers),
                runtimes,
                runtime_manager: None,
                database_snapshot: database_runtime_snapshot,
                fallback_defaults: crate::config::EffectiveProviderBindings::default(),
                build_context: provider_build_context,
                diagnostics: provider_diagnostics,
                prewarm: None,
                health: provider_health,
                packages: Arc::default(),
                llm_usage,
                _llm_usage_flush_worker: llm_usage_flush_worker,
            },
            notification_hub,
            crawl_service: Arc::new(std::sync::OnceLock::new()),
            web_assistant: Arc::new(Default::default()),
            admin_auth,
            voice: VoiceServices {
                worker_supervisor: supervisor,
                active_turn_limiter: Arc::new(ActiveTurnLimiter::new(
                    config.limits.max_active_turns,
                )),
                pilot_admission,
                session_metrics: Arc::default(),
                speaker_runtime: None,
                history,
                writer_outcome_probe: None,
            },
            database: database.map(Arc::new),
            secret_resolver,
            external_mcp,
            external_mcp_admission,
            lifecycle,
            config,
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
        self.system.logs = system_logs;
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
        self.voice
            .history
            .as_ref()
            .and_then(|archive| archive.writer())
    }

    /// The archival writer's bounded counters, or `None` when there is no writer to count for.  An
    /// operator or a test reads the archive's behaviour through these; nothing else about the
    /// writer is observable.
    pub fn history_metrics(&self) -> Option<Arc<HistoryWriterMetrics>> {
        Some(Arc::clone(self.history_writer()?.metrics()))
    }

    /// Installs the test-only writer outcome probe; see [`WriterOutcomeProbe`].
    pub fn with_writer_outcome_probe(mut self, probe: Arc<dyn WriterOutcomeProbe>) -> Self {
        self.voice.writer_outcome_probe = Some(probe);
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

    /// Reads Model Packages from `inventory` instead of `models/`. Tests use it so they never
    /// depend on this host's model files.
    pub fn with_model_inventory(
        mut self,
        inventory: crate::services::provider::model_packages::ModelInventory,
    ) -> Self {
        self.model_providers.packages = Arc::new(
            crate::services::provider::model_packages::ModelPackages::from_inventory(inventory),
        );
        self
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
        let loaded = loaded_from_provider_set(&config, &providers)
            .expect("test provider set must use a valid worker runtime configuration");
        let mut state = Self::new_with_database_runtime_snapshot_resolver_and_shutdown(
            config,
            loaded,
            database,
            None,
            secret_resolver,
            lifecycle,
        );
        state.model_providers.fallback_defaults = injected_defaults();
        state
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

/// Key of the single instance an injected ProviderSet is published under.
const INJECTED_PROVIDER_KEY: &str = "test";

/// Every type falls back to the injected `test` instance.
pub(super) fn injected_defaults() -> crate::config::EffectiveProviderBindings {
    let id = INJECTED_PROVIDER_KEY.to_owned();
    crate::config::EffectiveProviderBindings {
        vad: id.clone(),
        asr: id.clone(),
        llm: id.clone(),
        tts: id,
        speaker: None,
    }
}

/// Publishes an injected ProviderSet as already-loaded runtime under the single `test` instance
/// id.  Deterministic routers use it so no model is ever prepared in a test process.
pub(super) fn loaded_from_provider_set(
    config: &AppConfig,
    providers: &ProviderSet,
) -> Result<LoadedProviders, WorkerRuntimeConstructionError> {
    let id = INJECTED_PROVIDER_KEY.to_owned();
    let vad = providers.vad_provider();
    let asr = providers.asr_provider();
    let llm = providers.llm_provider();
    let tts = providers.tts_provider();
    let capacity = crate::providers::capacity::CapacityPlan::new(config);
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
    let (segmenter, pre_roll) = crate::providers::vad_timing(providers.vad_timing());
    Ok(LoadedProviders {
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
    })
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

/// The profile key and snapshot of a stored default. None refuses admission.
fn server_default_slot(
    binding: &crate::database::admission::AdmittedProviderBinding,
) -> Option<(String, Arc<crate::database::DesiredProvider>)> {
    let snapshot = binding
        .snapshot
        .as_ref()
        .filter(|_| binding.provider_enabled)?;
    Some((snapshot.key.clone(), Arc::clone(snapshot)))
}
