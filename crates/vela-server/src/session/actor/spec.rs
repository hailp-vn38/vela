//! What a Voice Session is built from.
use super::*;

/// Everything one Voice Session starts with.
///
/// Admission fills in every field, so a part it forgets fails to compile instead of leaving the
/// session on a silent default. Only [`SessionSpec::minimal`] chooses values itself.
pub struct SessionSpec {
    pub session_id: String,
    pub lanes: SessionLanes,
    /// `None` runs on the loopback adapter, which closes a turn normally as soon as its
    /// `FinishTurn` is queued.
    pub(crate) writer: Option<SessionWriter>,
    pub runtimes: SessionRuntimes,
    pub features: crate::session::SessionFeatures,
    /// The snapshot admission resolved. The actor never re-reads any part of it, so a later
    /// Template, Agent, Provider or External MCP mutation cannot reach this session.
    pub admitted: AdmittedSessionProfile,
    pub limits: SessionLimits,
    pub speech_output: crate::config::SpeechOutputConfig,
    pub barge_in: BargeInPolicy,
    pub(crate) tools: SessionTools,
    /// Bound on the Provider Capacity wait for Voice LLM starts and the first TTS segment.
    pub voice_admission_wait: Option<Duration>,
    pub pilot_admission: crate::session::pilot::PilotAdmission,
    pub metrics: std::sync::Arc<crate::session::SessionMetrics>,
    /// The gate the listener, the admission resolver and the External MCP limiter also hold, which
    /// is what makes shutdown a single decision.
    pub admission_gate: std::sync::Arc<AdmissionGate>,
    /// Present only when the client negotiated `features.direct_tts`.
    pub(crate) client_direct_speech: Option<ClientDirectSpeech>,
    /// Every external close signal of the connection.
    pub(crate) closes: Vec<CancellationToken>,
    /// Present only when capture is enabled and the session has the database identity its records
    /// are attributed to.
    pub transcript: Option<TranscriptCapture>,
    /// Present only when the Agent policy resolved to `observe`; frozen for the connection.
    pub speaker_observe: Option<std::sync::Arc<SpeakerObserve>>,
    pub(crate) reminders: SessionReminderLinks,
}

/// Where the actor sends, and what fences those lanes.
pub struct SessionLanes {
    pub control: mpsc::Sender<OutboundMessage>,
    pub urgent: mpsc::Sender<OutboundMessage>,
    pub audio: mpsc::Sender<OutboundMessage>,
    pub generation_gate: std::sync::Arc<GenerationGate>,
    pub shutdown: watch::Sender<bool>,
}

/// The actor's side of a real WebSocket Writer.
pub(crate) struct SessionWriter {
    pub(crate) events: mpsc::Receiver<WriterEvent>,
    /// Becomes `true` once the writer has stopped.
    pub(crate) terminal: watch::Receiver<bool>,
    /// Test-only; see [`WriterOutcomeProbe`].
    pub(crate) probe: Option<std::sync::Arc<dyn WriterOutcomeProbe>>,
}

/// Caps from a configuration the deployment already validated; nothing here re-checks them.
pub struct SessionLimits {
    pub max_capture_frames: usize,
    pub max_history_messages: usize,
    pub max_tool_result_chars: usize,
    pub tool_rounds: ToolRoundLimits,
    /// Ingress held back while a Template switch is prepared.
    pub switch_ingress_capacity: usize,
    pub switch_max_frame_bytes: usize,
}

/// What this session may call besides its admitted External MCP tools.
#[derive(Default)]
pub(crate) struct SessionTools {
    pub(crate) device_mcp: DeviceMcpLink,
    pub(crate) system_mcp: Option<crate::tools::host::HostRoute>,
    pub(crate) reminder_tools: Option<crate::services::notifications::SessionReminderTools>,
    pub(crate) memory: Option<crate::session::SessionMemory>,
    pub(crate) wiki: Option<std::sync::Arc<crate::tools::knowledge_mcp::KnowledgeMcp>>,
    pub(crate) job_submit: Option<crate::services::task_flow::VoiceTaskSubmit>,
    /// The session's own mailbox, where a submitted Task reports back. Held weakly by the actor.
    pub(crate) job_mailbox: Option<mpsc::Sender<SessionEvent>>,
}

#[derive(Default)]
pub(crate) struct SessionReminderLinks {
    /// Wakes the reminder scheduler when this session returns to an idle turn boundary.
    pub(crate) turn_wakeup: Option<std::sync::Arc<tokio::sync::Notify>>,
    /// Reports server-side reminder playback failures and interruptions.
    pub(crate) events: Option<mpsc::Sender<crate::protocol::ReminderEvent>>,
}

pub(crate) struct ClientDirectSpeech {
    pub(crate) device: i64,
    pub(crate) sessions:
        std::sync::Arc<crate::services::active_device_sessions::ActiveDeviceSessions>,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionOpenError {
    #[error("session audio initialization failed: {0}")]
    Audio(#[from] crate::audio::AudioError),
    #[error("session prompt is invalid: {0}")]
    Prompt(#[from] crate::session::prompt::PromptError),
}

impl SessionSpec {
    /// A session with every optional part off, control and urgent sharing one lane, and no writer.
    /// For actor-only tests; admission fills in the whole spec instead.
    #[doc(hidden)]
    pub fn minimal(
        session_id: String,
        control: mpsc::Sender<OutboundMessage>,
        audio: mpsc::Sender<OutboundMessage>,
        max_capture_frames: usize,
        max_history_messages: usize,
        runtimes: SessionRuntimes,
    ) -> Self {
        Self {
            session_id,
            lanes: SessionLanes {
                urgent: control.clone(),
                control,
                audio,
                generation_gate: std::sync::Arc::new(GenerationGate::new()),
                shutdown: watch::channel(false).0,
            },
            writer: None,
            runtimes,
            features: Default::default(),
            admitted: AdmittedSessionProfile {
                active: ActiveTemplateProfile::server_default(),
                switch_catalog: TemplateSwitchCatalog::default(),
                external_mcp: SessionExternalMcp::default(),
            },
            limits: SessionLimits {
                max_capture_frames,
                max_history_messages,
                max_tool_result_chars: 4_096,
                tool_rounds: ToolRoundLimits::default(),
                switch_ingress_capacity: crate::config::LimitsConfig::default().session_event_queue,
                switch_max_frame_bytes: crate::config::WebsocketConfig::default().max_frame_bytes,
            },
            speech_output: Default::default(),
            barge_in: BargeInPolicy::default(),
            tools: SessionTools::default(),
            voice_admission_wait: None,
            pilot_admission: crate::session::pilot::PilotAdmission::new(false),
            metrics: Default::default(),
            // Nothing outside an application can close admission.
            admission_gate: AdmissionGate::open(),
            client_direct_speech: None,
            closes: Vec::new(),
            transcript: None,
            speaker_observe: None,
            reminders: SessionReminderLinks::default(),
        }
    }
}
