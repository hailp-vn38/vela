//! The domains `AppState` is made of. Each groups the handles that serve one part of the server.
use super::*;

/// ASR, VAD, LLM and TTS providers: what is loaded, how it is built, and how healthy it is.
#[derive(Clone)]
pub struct ModelProviders {
    pub catalog: Arc<ProviderCatalog>,
    pub runtimes: Arc<RuntimeCatalog>,
    pub runtime_manager: Option<Arc<crate::services::provider_runtime::ProviderRuntimeManager>>,
    pub database_snapshot: Option<Arc<DatabaseRuntimeSnapshot>>,
    /// Providers a session falls back to when neither its Template nor a stored server default
    /// names one. Empty in a deployment, where defaults live in the database (ADR 0171); an
    /// injected test ProviderSet points every type at its single `test` instance.
    pub(crate) fallback_defaults: crate::config::EffectiveProviderBindings,
    pub(crate) build_context: Arc<crate::providers::ProviderBuildContext>,
    /// One process-wide diagnostic boundary shared by all future Admin provider-test routes.
    pub diagnostics: Arc<ProviderDiagnosticService>,
    pub(crate) prewarm: Option<Arc<crate::services::provider_prewarm::ProviderPrewarm>>,
    /// Process-local provider health observations shared by Admin and provider traffic.
    pub(crate) health: crate::services::provider::health::ProviderHealth,
    /// Model Packages downloaded from the Admin web (ADR 0171).
    pub(crate) packages: Arc<crate::services::provider::model_packages::ModelPackages>,
    /// Metadata-only token counters, shared by all materialized LLM adapters.
    pub(crate) llm_usage: Option<Arc<crate::services::llm_usage::LlmUsageLedger>>,
    /// The periodic flush worker is held with application state and cancelled by lifecycle.
    pub(crate) _llm_usage_flush_worker: Option<Arc<crate::services::llm_usage::UsageFlushWorker>>,
}

/// Physical Devices: who is connected, how to reach them, and how new ones enroll.
#[derive(Clone)]
pub struct DeviceServices {
    pub active_sessions: Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
    pub presence: Arc<crate::services::device::presence::DevicePresence>,
    /// Present only when `[device_push]` is enabled.
    pub push: Option<Arc<crate::services::device_push::DevicePush>>,
    /// Uploaded firmware releases; `None` without a database file to keep them next to.
    pub(crate) firmware: Option<Arc<crate::services::firmware::FirmwareStore>>,
    /// Independent from transcript capture: pending enrollment correctness never depends on this
    /// task, but terminal retention must remain bounded when enrollment is enabled.
    pub enrollment_cleaner: Option<Arc<EnrollmentCleaner>>,
    /// Static prompt assets and independent capacity for connections awaiting an Enrollment Claim.
    /// Filled at startup, or when WebSocket enrollment is turned on from the Admin web.
    pub enrollment_runtime:
        Arc<std::sync::OnceLock<Arc<crate::services::device_enrollment::EnrollmentRuntime>>>,
}

/// What the Admin System pages report and change.
#[derive(Clone)]
pub struct SystemServices {
    /// Monotonic process-local start marker used only by the safe Admin system summary.
    pub started_at: Instant,
    /// Identity of this process incarnation, pinned into enrollment drafts as provenance so a
    /// restart can detect a stale runtime and repin a still-compatible draft.
    pub runtime_id: String,
    pub metrics: Arc<crate::services::system_metrics::SystemMetrics>,
    pub(crate) live: Arc<std::sync::OnceLock<Arc<crate::services::system::live::SystemLive>>>,
    pub logs: Arc<crate::services::system_logs::SystemLogHub>,
    pub(crate) settings: Arc<crate::services::system::settings::SystemSettingsControl>,
    pub(crate) mcp: Option<Arc<crate::tools::system_mcp::SystemMcp>>,
}

/// What Voice Sessions share: worker supervision, turn admission and the transcript archive.
#[derive(Clone)]
pub struct VoiceServices {
    pub worker_supervisor: Arc<WorkerSupervisor>,
    pub active_turn_limiter: Arc<ActiveTurnLimiter>,
    pub pilot_admission: crate::session::pilot::PilotAdmission,
    pub session_metrics: Arc<crate::session::SessionMetrics>,
    /// One process-owned CAM++ extractor shared by enrollment and voice sessions.
    pub speaker_runtime: Option<Arc<crate::workers::SpeakerRuntime>>,
    /// The optional Persistent Transcript: the one archival writer every session shares plus the
    /// retention job. None only in incomplete injected state without the required database.
    pub history: Option<Arc<HistoryArchive>>,
    /// Test-only; see [`WriterOutcomeProbe`]. Production leaves it unset.
    pub writer_outcome_probe: Option<Arc<dyn WriterOutcomeProbe>>,
}
