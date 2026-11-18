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
pub struct AsrStreamLease(SlotLease);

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
        self.core.readiness()
    }

    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        self.core.health_flags()
    }

    /// Physical work remains occupied until terminal acknowledgement, including quarantine.
    fn work_pending(&self) -> bool {
        self.core.work_pending()
    }

    /// Closes admission. A terminal event alone cannot acknowledge native destruction.
    fn shutdown_acknowledged(&self) -> bool {
        self.core.shutdown_acknowledged()
    }
}

impl AsrWorkerRuntime {
    pub(crate) async fn wait_pilot_work_idle(&self) {
        self.core.wait_idle().await;
    }

    /// Creates an on-demand runtime. Each lease opens its own session. `Final` and `Failed` are
    /// emitted from the worker while the session is still alive; `Cancelled` is emitted only after
    /// the session is dropped and the worker permit and busy guard are released.
    pub fn on_demand(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::build_on_demand(provider, config, admission)
    }

    /// On-demand construction variant using an admission view owned by the provider catalog.
    pub(crate) fn on_demand_with_admission(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        Self::build_on_demand(provider, config, admission)
    }

    fn build_on_demand(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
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
        Self::build_retained(provider, config, admission)
    }

    /// Retained construction variant using catalog-owned admission accounting.
    pub(crate) fn retained_with_admission(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
        config.validate().map_err(AsrWorkerError::InvalidConfig)?;
        Self::build_retained(provider, config, admission)
    }

    fn build_retained(
        provider: Arc<dyn AsrProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, AsrWorkerError> {
        let core = SlotRuntime::new_retained(provider, config, admission)
            .map_err(|_| AsrWorkerError::Initialization)?;
        Ok(Self {
            core: Arc::new(core),
            sourcing: SessionSourcing::Retained,
        })
    }

    pub(crate) fn logical_view(&self, quota: ProviderRuntimeAdmission) -> Self {
        Self {
            core: Arc::new(self.core.logical_view(quota)),
            sourcing: self.sourcing,
        }
    }

    /// Closes admission. A terminal event alone cannot acknowledge native destruction.
    pub fn shutdown_acknowledged(&self) -> bool {
        self.core.shutdown_acknowledged()
    }

    pub fn session_sourcing(&self) -> SessionSourcing {
        self.sourcing
    }

    /// Handle through which `WorkerSupervisor` routes this runtime's events and deadlines.
    pub fn supervised(&self) -> super::SupervisedRuntime {
        super::SupervisedRuntime::new(self.core.clone())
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
            .map(AsrStreamLease)
            .map_err(AsrWorkerError::from)
    }

    pub fn has_background_capacity(&self) -> bool {
        self.core.has_background_capacity()
    }

    pub fn open_background(&self) -> Result<AsrBackgroundOperation, AsrWorkerError> {
        let (core, ingress) = self.core.isolated_ingress();
        let runtime = Self {
            core: Arc::new(core),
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
        Ok(AsrBackgroundOperation::new(
            runtime, ingress, lease, completed,
        ))
    }

    /// Acquires capacity for a bounded diagnostic operation.
    pub fn admit_diagnostic(&self) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        self.core.admit_diagnostic()
    }

    /// Builds a standalone diagnostic operation without loading or reconfiguring the provider.
    /// Admission remains owned by `ProviderDiagnosticService`.
    pub fn diagnostic(&self, pcm: PcmF32Mono) -> AsrDiagnosticOperation {
        let source = match self.core.pool() {
            Some(pool) => kind::AsrSessionSource::Retained(Arc::clone(pool)),
            None => kind::AsrSessionSource::Provider(Arc::clone(self.core.provider())),
        };
        AsrDiagnosticOperation::new(source, pcm)
    }

    pub fn send(&self, lease: AsrStreamLease, command: AsrCommand) -> Result<(), AsrWorkerError> {
        self.core
            .send(lease.0, command)
            .map_err(AsrWorkerError::from)
    }

    /// Deterministic test driver that routes events through the session mailbox.
    /// It is safe alongside `WorkerSupervisor` and is the only supported way to
    /// drive this runtime outside the production supervisor.
    pub fn supervise_pending(&self) {
        self.core.supervise_pending();
    }
}

impl From<SlotError> for AsrWorkerError {
    fn from(error: SlotError) -> Self {
        match error {
            SlotError::Initialization => Self::Initialization,
            SlotError::Capacity => Self::Capacity,
            SlotError::UnknownLease => Self::UnknownLease,
            SlotError::QueueFull => Self::QueueFull,
        }
    }
}
