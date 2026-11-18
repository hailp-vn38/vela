use std::sync::Arc;

use tokio::sync::mpsc as session_mpsc;

use crate::{
    audio::PcmF32Mono,
    providers::AsrProvider,
    workers::{
        ProviderAdmissionError, ProviderCapacityPermit, ProviderRuntimeAdmission, SessionSourcing,
        WorkerIdentity, WorkerRuntimeConfig,
        slot::{SlotError, SlotLease, SlotOptions, SlotRuntime},
    },
};

mod background;
mod diagnostic;
mod kind;
pub use background::AsrBackgroundOperation;
pub use diagnostic::AsrDiagnosticOperation;
use kind::AsrKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AsrStreamLease(u64);

#[derive(Debug)]
pub enum AsrCommand {
    Push(PcmF32Mono),
    Finish,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrWorkerEvent {
    Opened {
        identity: WorkerIdentity,
    },
    Final {
        identity: WorkerIdentity,
        text: String,
        segments: Vec<crate::providers::AsrTimedSegment>,
    },
    Failed {
        identity: WorkerIdentity,
    },
    Cancelled {
        identity: WorkerIdentity,
    },
    FinalTimedOut {
        identity: WorkerIdentity,
    },
    CleanupTimedOut {
        identity: WorkerIdentity,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum AsrWorkerError {
    #[error("worker runtime configuration is invalid: {0}")]
    InvalidConfig(&'static str),
    #[error("ASR worker initialization failed")]
    Initialization,
    #[error("ASR worker capacity is exhausted")]
    Capacity,
    #[error("ASR stream lease is not active")]
    UnknownLease,
    #[error("ASR worker command queue is full")]
    QueueFull,
}

#[derive(Clone)]
pub struct AsrWorkerRuntime {
    core: Arc<SlotRuntime<AsrKind>>,
    sourcing: SessionSourcing,
}

impl super::ResidentRuntime for AsrWorkerRuntime {
    fn readiness(&self) -> super::NativeReadiness {
        AsrWorkerRuntime::readiness(self)
    }

    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        AsrWorkerRuntime::health_flags(self)
    }

    fn work_pending(&self) -> bool {
        self.pilot_work_pending()
    }

    fn shutdown_acknowledged(&self) -> bool {
        AsrWorkerRuntime::shutdown_acknowledged(self)
    }
}

impl AsrWorkerRuntime {
    /// Physical work remains occupied until terminal acknowledgement, including quarantine.
    pub(crate) fn pilot_work_pending(&self) -> bool {
        self.core.work_pending()
    }

    pub(crate) async fn wait_pilot_work_idle(&self) {
        self.core.wait_idle().await;
    }

    /// Creates an on-demand runtime. Each lease opens a session, and terminal events are emitted
    /// from that worker before its session is dropped.
    pub fn on_demand(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::on_demand_with_admission(provider, config, admission)
    }

    /// On-demand construction variant using an admission view owned by the provider catalog.
    pub(crate) fn on_demand_with_admission(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        Ok(Self {
            core: Arc::new(SlotRuntime::new_on_demand(provider, config, admission)),
            sourcing: SessionSourcing::OnDemand,
        })
    }

    /// Creates a runtime backed by warm retained sessions. Terminal events are emitted only
    /// after the session reset, worker permit release, and busy-guard release have completed.
    pub fn retained(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::retained_with_admission(provider, config, admission)
    }

    /// Retained construction variant using catalog-owned admission accounting.
    pub(crate) fn retained_with_admission(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        let core = SlotRuntime::new_retained(provider, config, admission)
            .map_err(|_| AsrWorkerError::Initialization)?;
        Ok(Self {
            core: Arc::new(core),
            sourcing: SessionSourcing::Retained,
        })
    }

    pub fn session_sourcing(&self) -> SessionSourcing {
        self.sourcing
    }

    /// Closes admission. A terminal event alone cannot acknowledge native destruction.
    pub fn shutdown_acknowledged(&self) -> bool {
        self.core.shutdown_acknowledged()
    }

    pub(crate) fn readiness(&self) -> super::NativeReadiness {
        self.core.readiness()
    }

    pub(crate) fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        self.core.health_flags()
    }

    pub(crate) fn logical_view(&self, quota: ProviderRuntimeAdmission) -> Self {
        Self {
            core: Arc::new(self.core.logical_view(quota)),
            sourcing: self.sourcing,
        }
    }

    pub(in crate::workers) fn supervised_core(&self) -> Arc<dyn super::Supervised> {
        let core: Arc<dyn super::Supervised> = self.core.clone();
        core
    }

    pub fn runtime_config(&self) -> WorkerRuntimeConfig {
        self.core.runtime_config()
    }

    pub fn provider(&self) -> &Arc<dyn AsrProvider> {
        self.core.provider()
    }

    pub fn adapter(&self) -> &'static str {
        self.provider().adapter()
    }

    /// Registers exactly one actor mailbox for this Voice Session. The runtime is the sole
    /// consumer of worker events and routes them by immutable session identity.
    pub fn register_session(&self, session: &str) -> session_mpsc::Receiver<AsrWorkerEvent> {
        self.core.register_session(session)
    }

    pub fn unregister_session(&self, session: &str) {
        self.core.unregister_session(session);
    }

    pub fn open(&self, identity: WorkerIdentity) -> Result<AsrStreamLease, AsrWorkerError> {
        let permit = self
            .core
            .admit_voice()
            .map_err(|_| AsrWorkerError::Capacity)?;
        self.open_with_options(
            identity,
            SlotOptions {
                permit: Some(permit),
                ..SlotOptions::default()
            },
        )
    }

    fn open_with_options(
        &self,
        identity: WorkerIdentity,
        options: SlotOptions,
    ) -> Result<AsrStreamLease, AsrWorkerError> {
        self.core
            .open_with(identity, options)
            .map(|lease| AsrStreamLease(lease.0))
            .map_err(map_slot_error)
    }

    pub fn has_background_capacity(&self) -> bool {
        self.core.has_background_capacity()
    }

    pub fn open_background(&self) -> Result<AsrBackgroundOperation, AsrWorkerError> {
        let runtime = Self {
            core: Arc::new(self.core.isolated_ingress()),
            sourcing: self.sourcing,
        };
        let permit = runtime
            .core
            .admit_background()
            .map_err(|_| AsrWorkerError::Capacity)?;
        let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let identity =
            WorkerIdentity::new(format!("background-asr:{}", uuid::Uuid::new_v4()), 0, 0);
        let lease = runtime.open_with_options(
            identity,
            SlotOptions {
                supervised_deadlines: false,
                completed: Some(Arc::clone(&completed)),
                permit: Some(permit),
            },
        )?;
        Ok(AsrBackgroundOperation::new(runtime, lease, completed))
    }

    /// Acquires capacity for a bounded diagnostic operation.
    pub fn admit_diagnostic(&self) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        self.core.admit_diagnostic()
    }

    /// Builds a standalone diagnostic operation without loading or reconfiguring the provider.
    /// Admission remains owned by `ProviderDiagnosticService`.
    pub fn diagnostic(&self, pcm: PcmF32Mono) -> AsrDiagnosticOperation {
        let provider: Arc<dyn AsrProvider> = match self.core.pool() {
            Some(pool) => Arc::new(Arc::clone(pool)),
            None => Arc::clone(self.core.provider()),
        };
        AsrDiagnosticOperation::new(provider, pcm)
    }

    pub fn send(&self, lease: AsrStreamLease, command: AsrCommand) -> Result<(), AsrWorkerError> {
        self.core
            .send(SlotLease(lease.0), command)
            .map_err(map_slot_error)
    }

    pub(in crate::workers) fn try_recv(&self) -> Option<AsrWorkerEvent> {
        self.core.try_recv()
    }

    /// Deterministic test driver that routes events through the session mailbox.
    /// It is safe alongside `WorkerSupervisor` and is the only supported way to
    /// drive this runtime outside the production supervisor.
    pub fn supervise_pending(&self) {
        self.core.supervise_pending();
    }
}

fn map_slot_error(error: SlotError) -> AsrWorkerError {
    match error {
        SlotError::Initialization => AsrWorkerError::Initialization,
        SlotError::Capacity => AsrWorkerError::Capacity,
        SlotError::UnknownLease => AsrWorkerError::UnknownLease,
        SlotError::QueueFull => AsrWorkerError::QueueFull,
    }
}
