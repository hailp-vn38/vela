use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Default)]
pub(super) struct BackpressureWaker {
    mutex: Mutex<()>,
    condvar: Condvar,
}

impl BackpressureWaker {
    pub(super) fn wake(&self) {
        let _guard = self.mutex.lock().expect("TTS backpressure waker poisoned");
        self.condvar.notify_all();
    }

    pub(super) fn wait_for_space(&self, cancelled: &AtomicBool) {
        let guard = self.mutex.lock().expect("TTS backpressure waker poisoned");
        if !cancelled.load(Ordering::Acquire) {
            let _ = self
                .condvar
                .wait_timeout(guard, std::time::Duration::from_millis(5))
                .expect("TTS backpressure waker poisoned");
        }
    }
}

use tokio::time::Instant;

use super::{
    AdmissionWait, AdmissionWaitPoll, ProviderAdmissionError, ProviderCapacityPermit,
    ProviderRuntimeAdmission, ProviderWorkloadClass, VoiceAdmission, VoiceStart, VoiceStartPoll,
    WorkerRuntimeConfig,
};
use crate::{
    audio::PcmF32Mono,
    providers::{TtsDiagnosticRequest, TtsProvider, TtsSelection, TtsSynthesisRequest},
};

mod diagnostic;
mod pool;
mod stream;
#[cfg(test)]
mod tests;

use pool::{TtsPoolOwner, stop_and_join, worker_loop};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TtsLease(u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TtsStreamId(u64);

/// Nonblocking result when a stream requests a Voice segment with a bounded wait.
pub type TtsStreamStart = VoiceStart<TtsLease, TtsStreamStartWait>;

/// Poll result for a first segment waiting on Provider Capacity.
pub type TtsStreamStartPoll = VoiceStartPoll<TtsLease>;

/// Owns the first segment request while capacity is pending. The permit is consumed inside the
/// runtime after admission and becomes owned by the stream.
pub struct TtsStreamStartWait {
    runtime: TtsWorkerRuntime,
    stream: TtsStreamId,
    text: Option<String>,
    admission: AdmissionWait,
}

impl TtsStreamStartWait {
    /// Milliseconds since the first segment began waiting for Provider Capacity.
    pub fn waited_ms(&self, now: std::time::Instant) -> u64 {
        self.admission.waited_ms(now)
    }

    /// Worker failures after capacity was granted are start failures, not Capacity Refusals.
    pub fn poll(&mut self, now: std::time::Instant) -> TtsStreamStartPoll {
        match self.admission.poll(now) {
            AdmissionWaitPoll::Pending => TtsStreamStartPoll::Pending,
            AdmissionWaitPoll::Refused => TtsStreamStartPoll::Refused,
            AdmissionWaitPoll::Admitted(permit) => {
                let request = self
                    .runtime
                    .voice_request(self.text.take().expect("wait owns segment until admission"));
                match self
                    .runtime
                    .start_with_permit(Some(self.stream), request, Some(permit))
                {
                    Ok(lease) => TtsStreamStartPoll::Started(lease),
                    Err(_) => TtsStreamStartPoll::Failed,
                }
            }
        }
    }
}
#[derive(Debug)]
pub enum TtsWorkerEvent {
    Pcm(PcmF32Mono),
    Finished,
    Failed(crate::providers::TtsError),
    Cancelled,
    TimedOut,
    CleanupTimedOut,
}
impl TtsWorkerEvent {
    fn is_terminal(&self) -> bool {
        matches!(self, Self::Finished | Self::Failed(_) | Self::Cancelled)
    }
}
#[derive(Debug, thiserror::Error)]
pub enum TtsWorkerError {
    #[error("TTS worker capacity is exhausted")]
    Capacity,
    #[error("TTS worker initialization failed")]
    Initialization,
    #[error("TTS native cleanup has not acknowledged completion")]
    Quarantined,
    #[error("TTS worker configuration is invalid")]
    InvalidConfig,
    #[error("TTS stream binding does not match its logical runtime")]
    BindingMismatch,
    #[error("TTS worker lease is not active")]
    UnknownLease,
}

enum WorkerCommand {
    Start {
        request: TtsWorkRequest,
        cancelled: Arc<AtomicBool>,
        backpressure: Arc<BackpressureWaker>,
        events: mpsc::SyncSender<TtsWorkerEvent>,
    },
    Reset {
        pending: Arc<AtomicBool>,
        notify: Arc<tokio::sync::Notify>,
    },
    Shutdown,
}

enum TtsWorkRequest {
    Voice(TtsSynthesisRequest),
    Diagnostic {
        request: TtsSynthesisRequest,
        original: TtsDiagnosticRequest,
    },
}
struct WorkerRecord {
    command_tx: mpsc::SyncSender<WorkerCommand>,
    busy: bool,
    stream: Option<TtsStreamId>,
    quarantined: bool,
    healthy: Arc<AtomicBool>,
    reset_pending: Arc<AtomicBool>,
    reset_notify: Arc<tokio::sync::Notify>,
    thread: Option<thread::JoinHandle<()>>,
}
struct Slot {
    worker: usize,
    stream: Option<TtsStreamId>,
    cancelled: Arc<AtomicBool>,
    backpressure: Arc<BackpressureWaker>,
    events: Arc<Mutex<mpsc::Receiver<TtsWorkerEvent>>>,
    deadline: Instant,
    refresh_on_pcm: bool,
    cleanup_deadline: Option<Instant>,
    quarantined: bool,
    cleanup_reported: bool,
    /// Held only for its `Drop`: releasing the slot returns this Provider Capacity.
    permit: Option<ProviderCapacityPermit>,
}
struct State {
    closed: bool,
    unloading: bool,
    unloaded: bool,
    next: u64,
    next_stream: u64,
    slots: HashMap<TtsLease, Slot>,
    streams: HashMap<TtsStreamId, StreamRecord>,
    closed_streams: HashSet<TtsStreamId>,
    workers: Vec<WorkerRecord>,
}

struct StreamRecord {
    worker: Option<usize>,
    permit: Option<ProviderCapacityPermit>,
    binding: TtsSelection,
}

/// Fixed native pool: a thread (and native sessions supplied by `TtsWorker`) is created once per
/// configured slot, never once per sentence.
#[derive(Clone)]
pub struct TtsWorkerRuntime {
    _owner: Arc<TtsPoolOwner>,
    readiness: super::NativeReadiness,
    provider: Arc<dyn TtsProvider>,
    config: WorkerRuntimeConfig,
    state: Arc<Mutex<State>>,
    admission: ProviderRuntimeAdmission,
    binding: TtsSelection,
}

impl super::ResidentRuntime for TtsWorkerRuntime {
    fn readiness(&self) -> super::NativeReadiness {
        TtsWorkerRuntime::readiness(self)
    }

    fn health_flags(&self) -> Vec<Arc<AtomicBool>> {
        TtsWorkerRuntime::health_flags(self)
    }

    fn work_pending(&self) -> bool {
        self.pilot_work_pending()
    }

    fn unload_ready(&self) -> bool {
        TtsWorkerRuntime::unload_ready(self)
    }

    fn shutdown_acknowledged(&self) -> bool {
        TtsWorkerRuntime::shutdown_acknowledged(self)
    }
}

/// Provider-boundary WAV returned by a TTS diagnostic. It deliberately never enters Voice
/// delivery conversion, resampling or Opus encoding.
pub struct TtsDiagnosticOutput {
    pub wav: Vec<u8>,
}

pub struct TtsDiagnosticOperation {
    runtime: Arc<TtsWorkerRuntime>,
    request: TtsDiagnosticRequest,
    lease: Option<TtsLease>,
    terminal: bool,
}

impl TtsWorkerRuntime {
    #[cfg(test)]
    pub(crate) fn active_work(&self) -> usize {
        self.admission.view_usage()
    }

    pub fn binding(&self) -> &TtsSelection {
        &self.binding
    }

    /// Physical work remains occupied until terminal acknowledgement, including quarantine.
    pub(crate) fn pilot_work_pending(&self) -> bool {
        self.admission.view_usage() != 0 || self.reset_pending()
    }
    pub(crate) async fn wait_pilot_work_idle(&self) {
        loop {
            self.admission.wait_until_idle().await;
            let reset_waiter = {
                let state = self.state.lock().expect("TTS worker state poisoned");
                state
                    .workers
                    .iter()
                    .find(|worker| worker.reset_pending.load(Ordering::Acquire))
                    .map(|worker| {
                        let flag = Arc::clone(&worker.reset_pending);
                        let notified = Arc::clone(&worker.reset_notify).notified_owned();
                        (flag, notified)
                    })
            };
            let Some((flag, notified)) = reset_waiter else {
                if !self.pilot_work_pending() {
                    return;
                }
                continue;
            };
            if flag.load(Ordering::Acquire) {
                notified.await;
            }
        }
    }
    pub(crate) fn reset_pending(&self) -> bool {
        self.state
            .lock()
            .expect("TTS worker state poisoned")
            .workers
            .iter()
            .any(|worker| worker.reset_pending.load(Ordering::Acquire))
    }

    /// Creates the fixed retained worker pool. Every native worker is initialized before this
    /// returns; `readiness()` reports that startup work separately from warmup work. Stream
    /// terminal events remain pull-based and are observed only when the caller invokes `poll`.
    pub fn retained(
        provider: Arc<dyn TtsProvider>,
        config: WorkerRuntimeConfig,
    ) -> Result<Self, TtsWorkerError> {
        Self::retained_with_binding(provider, config, TtsSelection::Default)
    }

    /// Creates the fixed retained worker pool for a specific logical TTS binding. Stream
    /// terminal events remain pull-based and are observed only when the caller invokes `poll`.
    pub fn retained_with_binding(
        provider: Arc<dyn TtsProvider>,
        config: WorkerRuntimeConfig,
        binding: TtsSelection,
    ) -> Result<Self, TtsWorkerError> {
        config
            .validate()
            .map_err(|_| TtsWorkerError::InvalidConfig)?;
        let admission =
            ProviderRuntimeAdmission::new(config.max_workers, config.voice_reserved_capacity);
        Self::retained_with_admission_and_binding(provider, config, admission, binding)
    }

    /// Blocking construction seam for provider materialization with shared admission accounting.
    /// The returned `readiness` records retained worker initialization and warmup durations.
    /// Retained construction variant using catalog-owned admission accounting. Stream terminal
    /// events remain pull-based and are observed only when the caller invokes `poll`.
    pub(crate) fn retained_with_admission_and_binding(
        provider: Arc<dyn TtsProvider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
        binding: TtsSelection,
    ) -> Result<Self, TtsWorkerError> {
        config
            .validate()
            .map_err(|_| TtsWorkerError::InvalidConfig)?;
        let mut readiness = super::NativeReadiness::default();
        // Every worker opens and warms its native session at the same time, so pool startup
        // costs about one worker's warmup instead of one per worker. Records are kept before
        // readiness is known so a failure can stop and join every thread already started.
        let mut workers: Vec<WorkerRecord> = Vec::with_capacity(config.max_workers);
        let mut pending_ready = Vec::with_capacity(config.max_workers);
        for index in 0..config.max_workers {
            let (command_tx, command_rx) = mpsc::sync_channel(config.command_capacity);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let worker_provider = Arc::clone(&provider);
            let healthy = Arc::new(AtomicBool::new(true));
            let worker_healthy = Arc::clone(&healthy);
            let spawn = thread::Builder::new()
                .name(format!("tts-native-{index}"))
                .spawn(move || worker_loop(worker_provider, command_rx, ready_tx, worker_healthy));
            let Ok(thread) = spawn else {
                return Err(if stop_and_join(&mut workers) {
                    TtsWorkerError::Initialization
                } else {
                    TtsWorkerError::Quarantined
                });
            };
            workers.push(WorkerRecord {
                command_tx,
                busy: false,
                stream: None,
                quarantined: false,
                healthy,
                reset_pending: Arc::new(AtomicBool::new(false)),
                reset_notify: Arc::new(tokio::sync::Notify::new()),
                thread: Some(thread),
            });
            pending_ready.push(ready_rx);
        }
        let mut all_ready = true;
        for ready_rx in pending_ready {
            match ready_rx.recv() {
                Ok(Some(worker_readiness)) => readiness.add(worker_readiness),
                _ => all_ready = false,
            }
        }
        if !all_ready {
            // A failed worker has already exited; the others leave on Shutdown after warmup.
            return Err(if stop_and_join(&mut workers) {
                TtsWorkerError::Initialization
            } else {
                TtsWorkerError::Quarantined
            });
        }
        let state = Arc::new(Mutex::new(State {
            closed: false,
            unloading: false,
            unloaded: false,
            next: 1,
            next_stream: 1,
            slots: HashMap::new(),
            streams: HashMap::new(),
            closed_streams: HashSet::new(),
            workers,
        }));
        Ok(Self {
            _owner: Arc::new(TtsPoolOwner(Arc::clone(&state))),
            readiness,
            provider,
            config,
            state,
            admission,
            binding,
        })
    }
    pub fn provider(&self) -> Arc<dyn TtsProvider> {
        Arc::clone(&self.provider)
    }
    /// Closes admission and joins retained workers. Call only on the manager's native
    /// unload thread: native destruction may block. An active stream or operation keeps
    /// ownership and accounting with the caller until its cleanup is acknowledged.
    pub(crate) fn readiness(&self) -> super::NativeReadiness {
        self.readiness
    }
    pub(crate) fn health_flags(&self) -> Vec<Arc<AtomicBool>> {
        self.state
            .lock()
            .expect("TTS worker state poisoned")
            .workers
            .iter()
            .map(|worker| Arc::clone(&worker.healthy))
            .collect()
    }

    pub(crate) fn logical_view(
        &self,
        quota: ProviderRuntimeAdmission,
        binding: TtsSelection,
    ) -> Self {
        let mut view = self.clone();
        view.admission = quota.composed(&self.admission);
        view.binding = binding;
        view
    }

    #[doc(hidden)]
    pub fn logical_view_for_test(&self, binding: TtsSelection) -> Self {
        self.logical_view(self.admission.clone(), binding)
    }
    /// The same preconditions `shutdown_acknowledged` checks, read without closing the pool: no
    /// operation, stream or admitted work remains, including a slot awaiting a late
    /// acknowledgement.
    pub fn unload_ready(&self) -> bool {
        let state = self.state.lock().expect("TTS worker state poisoned");
        state.unloaded
            || (!state.unloading
                && state.slots.is_empty()
                && state.streams.is_empty()
                && self.admission.active_work() == 0)
    }

    pub fn shutdown_acknowledged(&self) -> bool {
        let mut workers = {
            let mut state = self.state.lock().expect("TTS worker state poisoned");
            state.closed = true;
            self.admission.close();
            if state.unloaded {
                return true;
            }
            if state.unloading
                || !state.slots.is_empty()
                || !state.streams.is_empty()
                || self.admission.active_work() != 0
            {
                return false;
            }
            state.unloading = true;
            std::mem::take(&mut state.workers)
        };
        let acknowledged = stop_and_join(&mut workers);
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        state.unloaded = acknowledged;
        // A panicked destructor has no trustworthy cleanup acknowledgement. Do not retry
        // with an empty pool and accidentally report success.
        state.unloading = !acknowledged;
        acknowledged
    }
}
