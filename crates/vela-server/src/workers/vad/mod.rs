use std::sync::Arc;

use crate::{
    providers::{VadProbability, VadProvider},
    workers::{
        ProviderAdmissionError, ProviderCapacityPermit, ProviderRuntimeAdmission, SessionSourcing,
        WorkerIdentity, WorkerRuntimeConfig,
        slot::{SlotError, SlotLease, SlotOptions, SlotRuntime},
    },
};

mod diagnostic;
mod kind;
use kind::VadKind;
#[cfg(test)]
mod tests;

pub use diagnostic::VadDiagnosticOperation;
#[cfg(test)]
pub(super) use kind::VadRechunker;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VadWorkerLease(u64);

/// Identity of one semantic VAD capture cycle, independent of its pinned worker lease.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VadCaptureCycleId(u64);

impl VadCaptureCycleId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Debug)]
pub enum VadCommand {
    Push {
        cycle: VadCaptureCycleId,
        pcm: crate::audio::PcmF32Mono,
    },
    Reset {
        cycle: VadCaptureCycleId,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VadWorkerEvent {
    Opened {
        identity: WorkerIdentity,
    },
    Probability {
        identity: WorkerIdentity,
        cycle: VadCaptureCycleId,
        probability: VadProbability,
    },
    SpeechStart {
        identity: WorkerIdentity,
        cycle: VadCaptureCycleId,
        start_sample: u64,
    },
    SpeechEnd {
        identity: WorkerIdentity,
        cycle: VadCaptureCycleId,
        end_sample: u64,
    },
    ResetDone {
        identity: WorkerIdentity,
        cycle: VadCaptureCycleId,
    },
    Closed {
        identity: WorkerIdentity,
    },
    Failed {
        identity: WorkerIdentity,
    },
    ResetTimedOut {
        identity: WorkerIdentity,
    },
    CleanupTimedOut {
        identity: WorkerIdentity,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum VadWorkerError {
    #[error("worker runtime configuration is invalid: {0}")]
    InvalidConfig(&'static str),
    #[error("VAD native readiness failed")]
    Initialization,
    #[error("VAD worker capacity is exhausted")]
    Capacity,
    #[error("VAD worker lease is not active")]
    UnknownLease,
    #[error("VAD worker command queue is full")]
    QueueFull,
}

#[derive(Clone)]
pub struct VadWorkerRuntime {
    core: Arc<SlotRuntime<VadKind>>,
    sourcing: SessionSourcing,
}

impl super::ResidentRuntime for VadWorkerRuntime {
    fn readiness(&self) -> super::NativeReadiness {
        VadWorkerRuntime::readiness(self)
    }

    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        VadWorkerRuntime::health_flags(self)
    }

    fn work_pending(&self) -> bool {
        self.pilot_work_pending()
    }

    fn shutdown_acknowledged(&self) -> bool {
        VadWorkerRuntime::shutdown_acknowledged(self)
    }
}

impl VadWorkerRuntime {
    /// Physical work remains occupied until terminal acknowledgement, including quarantine.
    pub(crate) fn pilot_work_pending(&self) -> bool {
        self.core.work_pending()
    }

    pub(crate) async fn wait_pilot_work_idle(&self) {
        self.core.wait_idle().await;
    }

    /// Creates an on-demand runtime. Every lease opens its own session and terminal events are
    /// emitted from the worker before that session is dropped.
    pub fn on_demand(
        provider: Arc<dyn VadProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, VadWorkerError> {
        config.validate().map_err(VadWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::on_demand_with_admission(provider, config, admission)
    }

    /// On-demand construction variant using an admission view owned by the provider catalog.
    pub(crate) fn on_demand_with_admission(
        provider: Arc<dyn VadProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, VadWorkerError> {
        config.validate().map_err(VadWorkerError::InvalidConfig)?;
        Ok(Self {
            core: Arc::new(SlotRuntime::new_on_demand(provider, config, admission)),
            sourcing: SessionSourcing::OnDemand,
        })
    }

    /// Creates a runtime backed by warm retained sessions. Terminal events are emitted only
    /// after reset and native worker permit release have completed.
    pub fn retained(
        provider: Arc<dyn VadProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, VadWorkerError> {
        config.validate().map_err(VadWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::retained_with_admission(provider, config, admission)
    }

    /// Retained construction variant using catalog-owned admission accounting.
    pub(crate) fn retained_with_admission(
        provider: Arc<dyn VadProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, VadWorkerError> {
        config.validate().map_err(VadWorkerError::InvalidConfig)?;
        let core = SlotRuntime::new_retained(provider, config, admission)
            .map_err(|_| VadWorkerError::Initialization)?;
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

    /// Registers one actor mailbox for a complete Auto cycle. Worker events are routed by
    /// session identity by the application-owned supervisor, never consumed by actors globally.
    pub fn register_session(&self, session: &str) -> tokio::sync::mpsc::Receiver<VadWorkerEvent> {
        self.core.register_session(session)
    }

    pub fn unregister_session(&self, session: &str) {
        self.core.unregister_session(session);
    }

    pub fn open(&self, identity: WorkerIdentity) -> Result<VadWorkerLease, VadWorkerError> {
        let permit = self
            .core
            .admit_voice()
            .map_err(|_| VadWorkerError::Capacity)?;
        self.open_with_options(
            identity,
            SlotOptions {
                permit: Some(permit),
                ..SlotOptions::default()
            },
        )
    }

    /// Opens the worker side of an Admin diagnostic after `ProviderDiagnosticService` has
    /// already admitted its exact Diagnostic permit. It must never take a second Voice permit.
    pub(super) fn open_diagnostic(
        &self,
        identity: WorkerIdentity,
    ) -> Result<VadWorkerLease, VadWorkerError> {
        self.open_with_options(
            identity,
            SlotOptions {
                permit: None,
                ..SlotOptions::default()
            },
        )
    }

    fn open_with_options(
        &self,
        identity: WorkerIdentity,
        options: SlotOptions,
    ) -> Result<VadWorkerLease, VadWorkerError> {
        self.core
            .open_with(identity, options)
            .map(|lease| VadWorkerLease(lease.0))
            .map_err(map_slot_error)
    }

    /// Acquires only capacity not reserved for Voice work.
    pub fn admit_diagnostic(&self) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        self.core.admit_diagnostic()
    }

    /// Builds a standalone diagnostic against this already-materialized VAD provider. Admission
    /// remains owned by `ProviderDiagnosticService`; this never changes capture-cycle state.
    pub fn diagnostic(self: &Arc<Self>) -> VadDiagnosticOperation {
        VadDiagnosticOperation::new(Arc::clone(self))
    }

    pub(super) fn quarantine_diagnostic(&self, lease: VadWorkerLease) {
        self.core.quarantine(SlotLease(lease.0));
    }

    pub fn send(&self, lease: VadWorkerLease, command: VadCommand) -> Result<(), VadWorkerError> {
        self.core
            .send(SlotLease(lease.0), command)
            .map_err(map_slot_error)
    }

    #[allow(dead_code)]
    pub(in crate::workers) fn try_recv(&self) -> Option<VadWorkerEvent> {
        self.core.try_recv()
    }

    #[allow(dead_code)]
    pub(in crate::workers) fn recv_timeout(
        &self,
        timeout: std::time::Duration,
    ) -> Option<VadWorkerEvent> {
        self.core.recv_timeout(timeout)
    }

    /// Deterministic test driver that routes events through the session mailbox.
    /// It is safe alongside `WorkerSupervisor` and is the supported driver outside production.
    pub fn supervise_pending(&self) {
        self.core.supervise_pending();
    }
}

fn map_slot_error(error: SlotError) -> VadWorkerError {
    match error {
        SlotError::Initialization => VadWorkerError::Initialization,
        SlotError::Capacity => VadWorkerError::Capacity,
        SlotError::UnknownLease => VadWorkerError::UnknownLease,
        SlotError::QueueFull => VadWorkerError::QueueFull,
    }
}
