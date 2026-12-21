use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use orchestrator::RequestLimits;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;

use crate::{
    providers::{
        LlmCapabilityTag, LlmError, LlmEvent, LlmOperation, LlmProvider,
        llm::{ChatMessage, LlmRequest, ToolCall},
    },
    services::provider_diagnostic::{
        ProviderDiagnosticFailureCause, ProviderDiagnosticOperation,
        ProviderDiagnosticOperationError,
    },
    workers::{
        AdmissionWait, AdmissionWaitPoll, ProviderAdmissionError, ProviderCapacityPermit,
        ProviderRuntimeAdmission, ProviderWorkloadClass, VoiceAdmission, VoiceStart,
        VoiceStartPoll, WorkerIdentity,
    },
};

mod run;
use run::run_operation;

/// Why an LLM operation could not be accepted without exposing provider details.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LlmStartError {
    #[error("LLM operations require a Tokio runtime")]
    NoTokioRuntime,
    #[error("LLM operation capacity is exhausted")]
    Capacity,
}

/// Nonblocking result when a Voice Session starts an LLM operation with a bounded wait.
pub type LlmStart = VoiceStart<(), LlmStartWait>;

/// Poll result for an LLM operation waiting on Provider Capacity.
pub type LlmStartPoll = VoiceStartPoll<()>;

/// Owns the request while the operation waits; Provider Capacity permits stay inside the runtime.
pub struct LlmStartWait {
    runtime: LlmRuntime,
    identity: Option<WorkerIdentity>,
    request: Option<LlmRequest>,
    cancellation: Option<CancellationToken>,
    admission: AdmissionWait,
}

impl LlmStartWait {
    /// Milliseconds since this operation began waiting for Provider Capacity.
    pub fn waited_ms(&self, now: Instant) -> u64 {
        self.admission.waited_ms(now)
    }

    /// Admission failures after capacity was granted are start failures, not Capacity Refusals.
    pub fn poll(&mut self, now: Instant) -> LlmStartPoll {
        match self.admission.poll(now) {
            AdmissionWaitPoll::Pending => LlmStartPoll::Pending,
            AdmissionWaitPoll::Refused => LlmStartPoll::Refused,
            AdmissionWaitPoll::Admitted(permit) => {
                let started = self.runtime.start_with_permit(
                    self.identity
                        .take()
                        .expect("wait owns identity until admission"),
                    self.request
                        .take()
                        .expect("wait owns request until admission"),
                    self.cancellation
                        .take()
                        .expect("wait owns cancellation until admission"),
                    permit,
                );
                match started {
                    Ok(()) => LlmStartPoll::Started(()),
                    Err(_) => LlmStartPoll::Failed,
                }
            }
        }
    }
}

/// Coarse, redaction-safe reason a single-shot LLM operation could not complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LlmInvokeError {
    #[error("LLM operation capacity is exhausted")]
    Overloaded,
    #[error("LLM operation timed out")]
    Timeout,
    #[error("LLM provider does not support capability tag `{0}`")]
    UnsupportedCapability(&'static str),
    #[error("LLM provider rejected the request")]
    Rejected,
    #[error("LLM provider failed")]
    Failed,
}

/// Coarse, redaction-safe reason an LLM operation could not produce a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LlmFailureReason {
    OpenStream,
    Stream,
    TimedOut,
    RateLimited,
    Unauthorized,
    Rejected,
    Transient,
    /// The stream closed before the provider reported that it had finished.
    Truncated,
}

impl LlmFailureReason {
    /// The reason as the `llm_stream_failed` log names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenStream => "open_stream",
            Self::Stream => "stream",
            Self::TimedOut => "timed_out",
            Self::RateLimited => "rate_limited",
            Self::Unauthorized => "unauthorized",
            Self::Rejected => "rejected",
            Self::Transient => "transient",
            Self::Truncated => "truncated",
        }
    }
}

/// Identity-tagged LLM outcomes consumed only by the owning Voice Session.
#[derive(Clone, Debug, PartialEq)]
pub enum LlmRuntimeEvent {
    TextDelta {
        identity: WorkerIdentity,
        text: String,
    },
    ToolCall {
        identity: WorkerIdentity,
        call: ToolCall,
    },
    Finished {
        identity: WorkerIdentity,
    },
    Failed {
        identity: WorkerIdentity,
        reason: LlmFailureReason,
    },
    Cancelled {
        identity: WorkerIdentity,
    },
}

/// Application-owned bounded runtime for remote LLM operations.
#[derive(Clone)]
pub struct LlmRuntime {
    closed: Arc<AtomicBool>,
    provider: Arc<dyn LlmProvider>,
    admission: ProviderRuntimeAdmission,
    limits: RequestLimits,
    routes: Arc<Mutex<HashMap<String, mpsc::Sender<LlmRuntimeEvent>>>>,
    cancellations: Arc<Mutex<HashMap<WorkerIdentity, CancellationToken>>>,
}

impl super::ResidentRuntime for LlmRuntime {
    fn health_flags(&self) -> Vec<Arc<std::sync::atomic::AtomicBool>> {
        Vec::new()
    }

    /// Physical work remains occupied until terminal acknowledgement, including quarantine.
    fn work_pending(&self) -> bool {
        self.admission.view_usage() != 0
    }

    fn shutdown_acknowledged(&self) -> bool {
        LlmRuntime::shutdown_acknowledged(self)
    }
}

/// One bounded, tool-free LLM request that is independent of a Voice Session.
pub struct LlmDiagnosticOperation {
    provider: Arc<dyn LlmProvider>,
    request: LlmRequest,
    max_text_bytes: usize,
    cancellation: Option<CancellationToken>,
    terminal_acknowledged: bool,
    media: Arc<Mutex<Option<crate::providers::llm::LlmDiagnosticMedia>>>,
}

impl LlmDiagnosticOperation {
    pub fn media_slot(&self) -> Arc<Mutex<Option<crate::providers::llm::LlmDiagnosticMedia>>> {
        Arc::clone(&self.media)
    }
}

impl LlmRuntime {
    #[cfg(test)]
    pub(crate) fn active_work(&self) -> usize {
        self.admission.view_usage()
    }

    pub fn provider(&self) -> Arc<dyn LlmProvider> {
        Arc::clone(&self.provider)
    }

    pub fn supports_tools(&self) -> bool {
        self.provider.supports_tools()
    }

    pub(crate) async fn wait_pilot_work_idle(&self) {
        self.admission.wait_until_idle().await;
    }

    pub fn new(provider: Arc<dyn LlmProvider>, capacity: usize, timeout: Duration) -> Self {
        Self::new_with_voice_reservation(provider, capacity, 1, timeout)
    }

    pub fn new_with_voice_reservation(
        provider: Arc<dyn LlmProvider>,
        capacity: usize,
        voice_reserved_capacity: usize,
        timeout: Duration,
    ) -> Self {
        assert!(capacity > 0);
        assert!(voice_reserved_capacity > 0 && voice_reserved_capacity <= capacity);
        assert!(!timeout.is_zero());
        Self::new_with_admission(
            provider,
            ProviderRuntimeAdmission::new(capacity, voice_reserved_capacity),
            timeout,
        )
    }

    pub(crate) fn new_with_admission(
        provider: Arc<dyn LlmProvider>,
        admission: ProviderRuntimeAdmission,
        timeout: Duration,
    ) -> Self {
        Self::new_with_limits(provider, admission, RequestLimits::uniform(timeout))
    }

    /// Builds a runtime whose operations run under their own Request Limits.
    pub(crate) fn new_with_limits(
        provider: Arc<dyn LlmProvider>,
        admission: ProviderRuntimeAdmission,
        limits: RequestLimits,
    ) -> Self {
        Self {
            closed: Arc::new(AtomicBool::new(false)),
            provider,
            admission,
            limits,
            routes: Arc::new(Mutex::new(HashMap::new())),
            cancellations: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register_session(
        &self,
        session: &str,
        capacity: usize,
    ) -> mpsc::Receiver<LlmRuntimeEvent> {
        let (sender, receiver) = mpsc::channel(capacity);
        self.routes
            .lock()
            .expect("LLM routes lock")
            .insert(session.into(), sender);
        receiver
    }

    pub(crate) fn logical_view(&self, quota: ProviderRuntimeAdmission) -> Self {
        let mut view = self.clone();
        view.admission = quota.composed(&self.admission);
        view
    }
    pub fn shutdown_acknowledged(&self) -> bool {
        self.closed.store(true, Ordering::Release);
        self.admission.close();
        let cancellations = self.cancellations.lock().expect("LLM cancellations lock");
        cancellations.is_empty() && self.admission.view_usage() == 0
    }

    pub fn unregister_session(&self, session: &str) {
        self.routes.lock().expect("LLM routes lock").remove(session);
    }

    /// Accepts an operation only while global capacity is available. A permit is held by the task
    /// until it reports a terminal outcome or cancellation has dropped the provider stream.
    pub fn start(
        &self,
        identity: WorkerIdentity,
        request: LlmRequest,
        cancellation: CancellationToken,
    ) -> Result<(), LlmStartError> {
        ensure_tokio_runtime()?;
        let permit = self
            .admission
            .try_admit(ProviderWorkloadClass::Voice)
            .map_err(|_| LlmStartError::Capacity)?;
        self.start_with_permit(identity, request, cancellation, permit)
    }

    /// Starts immediately when capacity is available, otherwise returns a pollable wait that
    /// retains the request and cancellation until admission or refusal. `deadline == now` keeps
    /// the fail-fast behaviour of ADR-0009 without creating an Admission Wait.
    pub fn start_or_wait(
        &self,
        identity: WorkerIdentity,
        request: LlmRequest,
        cancellation: CancellationToken,
        now: Instant,
        deadline: Instant,
    ) -> LlmStart {
        // Check before queueing: a wait that can never spawn its task must not hold a ticket.
        if ensure_tokio_runtime().is_err() {
            return LlmStart::Failed;
        }
        match self.admission.admit_voice(now, deadline) {
            VoiceAdmission::Refused => LlmStart::Refused,
            VoiceAdmission::Admitted(permit) => {
                match self.start_with_permit(identity, request, cancellation, permit) {
                    Ok(()) => LlmStart::Started(()),
                    Err(_) => LlmStart::Failed,
                }
            }
            VoiceAdmission::Waiting(admission) => LlmStart::Waiting(Box::new(LlmStartWait {
                runtime: self.clone(),
                identity: Some(identity),
                request: Some(request),
                cancellation: Some(cancellation),
                admission,
            })),
        }
    }

    fn start_with_permit(
        &self,
        identity: WorkerIdentity,
        request: LlmRequest,
        cancellation: CancellationToken,
        permit: ProviderCapacityPermit,
    ) -> Result<(), LlmStartError> {
        ensure_tokio_runtime()?;
        {
            let mut cancellations = self.cancellations.lock().expect("LLM cancellations lock");
            if self.closed.load(Ordering::Acquire) {
                return Err(LlmStartError::Capacity);
            }
            cancellations.insert(identity.clone(), cancellation.clone());
        }
        let provider = Arc::clone(&self.provider);
        let routes = Arc::clone(&self.routes);
        let cancellations = Arc::clone(&self.cancellations);
        let limits = self.limits;
        let turn_span = tracing::info_span!(
            "voice_turn",
            session_id = %identity.session(),
            operation_id = identity.stream(),
            generation = identity.generation(),
        );
        tokio::spawn(
            async move {
                let route = routes
                    .lock()
                    .expect("LLM routes lock")
                    .get(identity.session())
                    .cloned();
                let terminal = if let Some(route) = &route {
                    run_operation(
                        provider,
                        identity.clone(),
                        request,
                        cancellation,
                        route.clone(),
                        limits,
                    )
                    .await
                } else {
                    LlmRuntimeEvent::Cancelled {
                        identity: identity.clone(),
                    }
                };
                cancellations
                    .lock()
                    .expect("LLM cancellations lock")
                    .remove(&identity);
                drop(permit);
                if let Some(route) = route {
                    // The operation is terminal before the actor receives this event, so a
                    // tool-result continuation can acquire capacity immediately.
                    let _ = route.send(terminal).await;
                }
            }
            .instrument(turn_span),
        );
        Ok(())
    }

    pub fn cancel(&self, identity: &WorkerIdentity) {
        if let Some(token) = self
            .cancellations
            .lock()
            .expect("LLM cancellations lock")
            .get(identity)
        {
            token.cancel();
        }
    }

    /// Executes a bounded single-shot operation under Voice workload capacity and the runtime's
    /// `max_total`.
    pub async fn invoke(
        &self,
        op: LlmOperation,
    ) -> Result<crate::providers::LlmOutput, LlmInvokeError> {
        self.provider
            .ensure_tag(op.required_tag())
            .map_err(|_| LlmInvokeError::UnsupportedCapability(op.required_tag().as_str()))?;
        let permit = {
            let _state = self.cancellations.lock().expect("LLM cancellations lock");
            if self.closed.load(Ordering::Acquire) {
                return Err(LlmInvokeError::Overloaded);
            }
            self.admission
                .try_admit(ProviderWorkloadClass::Voice)
                .map_err(|_| LlmInvokeError::Overloaded)?
        };
        let result = tokio::time::timeout(self.limits.max_total, self.provider.invoke(op)).await;
        drop(permit);
        match result {
            Ok(Ok(output)) => Ok(output),
            Ok(Err(LlmError::UnsupportedCapability(tag))) => {
                Err(LlmInvokeError::UnsupportedCapability(tag))
            }
            Ok(Err(LlmError::Rejected)) => Err(LlmInvokeError::Rejected),
            Ok(Err(
                LlmError::Failed
                | LlmError::ToolOutcomeUnknown
                | LlmError::RateLimited { .. }
                | LlmError::Transient
                | LlmError::Unauthorized,
            )) => Err(LlmInvokeError::Failed),
            Ok(Err(LlmError::Timeout)) | Err(_) => Err(LlmInvokeError::Timeout),
        }
    }

    /// Acquires capacity for a bounded diagnostic. The returned permit must live until the
    /// provider operation has acknowledged terminal completion or has been quarantined.
    pub fn admit_diagnostic(&self) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let _state = self.cancellations.lock().expect("LLM cancellations lock");
        if self.closed.load(Ordering::Acquire) {
            return Err(ProviderAdmissionError::Capacity);
        }
        self.admission.try_admit(ProviderWorkloadClass::Diagnostic)
    }

    /// Whether Background work can ever be admitted here. It is `false` when the Voice reservation
    /// takes the whole quota (`llm_concurrency = 1`), so a retry could never succeed.
    pub fn has_background_capacity(&self) -> bool {
        self.admission.has_background_capacity()
    }

    /// Acquires one Background slot for an Inference API call. It never takes the capacity kept for
    /// Voice, and it is refused while a Voice operation waits for capacity.
    pub fn admit_background(&self) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let _state = self.cancellations.lock().expect("LLM cancellations lock");
        if self.closed.load(Ordering::Acquire) {
            return Err(ProviderAdmissionError::Capacity);
        }
        self.admission.try_admit(ProviderWorkloadClass::Background)
    }

    /// Builds an operation for the already-materialized provider. Capacity is admitted by
    /// `ProviderDiagnosticService`, so constructing this value neither starts a request nor
    /// changes the runtime.
    pub fn diagnostic(&self, request: LlmRequest, max_text_bytes: usize) -> LlmDiagnosticOperation {
        debug_assert!(request.tools.is_empty());
        assert!(max_text_bytes > 0);
        LlmDiagnosticOperation {
            provider: Arc::clone(&self.provider),
            request,
            max_text_bytes,
            cancellation: None,
            terminal_acknowledged: false,
            media: Arc::new(Mutex::new(None)),
        }
    }
}

#[async_trait::async_trait]
impl ProviderDiagnosticOperation for LlmDiagnosticOperation {
    type Output = String;

    async fn execute(
        &mut self,
        cancellation: CancellationToken,
    ) -> Result<Self::Output, ProviderDiagnosticOperationError> {
        self.cancellation = Some(cancellation.clone());
        if !self.provider.supports_tag(LlmCapabilityTag::Chat) {
            let tag = self
                .provider
                .capability_tags()
                .first()
                .copied()
                .unwrap_or(LlmCapabilityTag::Chat);
            let prompt = self
                .request
                .messages
                .iter()
                .find_map(|msg| match msg {
                    ChatMessage::User { content } => Some(content.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "diagnostic".to_owned());
            let operation = LlmOperation::diagnostic_for(tag, prompt);
            let output = tokio::select! {
                _ = cancellation.cancelled() => return Err(ProviderDiagnosticOperationError::Failed(ProviderDiagnosticFailureCause::Unknown)),
                res = self.provider.invoke(operation) => res.map_err(|error| {
                    // Typed upstream rejections are terminal responses. Timeout/unknown
                    // failures still need cancellation acknowledgement or quarantine.
                    self.terminal_acknowledged = error.is_terminal_response();
                    ProviderDiagnosticOperationError::Failed((&error).into())
                })?,
            };
            self.terminal_acknowledged = true;
            let summary = output.diagnostic_summary();
            if summary.is_empty() || summary.len() > self.max_text_bytes {
                return Err(ProviderDiagnosticOperationError::InvalidResponse);
            }
            if let Ok(mut guard) = self.media.lock() {
                *guard = output.diagnostic_media();
            }
            return Ok(summary);
        }

        let mut stream = self
            .provider
            .stream(self.request.clone())
            .await
            .map_err(|error| {
                self.terminal_acknowledged = error.is_terminal_response();
                ProviderDiagnosticOperationError::Failed((&error).into())
            })?;
        let mut text = String::new();
        loop {
            tokio::select! {
                _ = cancellation.cancelled() => return Err(ProviderDiagnosticOperationError::Failed(ProviderDiagnosticFailureCause::Unknown)),
                item = stream.next() => match item {
                    Some(Ok(LlmEvent::Activity)) => {}
                    Some(Ok(LlmEvent::Usage(_))) => {}
                    Some(Ok(LlmEvent::TextDelta(delta))) => {
                        let Some(next_length) = text.len().checked_add(delta.len()) else {
                            return Err(ProviderDiagnosticOperationError::InvalidResponse);
                        };
                        if next_length > self.max_text_bytes {
                            return Err(ProviderDiagnosticOperationError::InvalidResponse);
                        }
                        text.push_str(&delta);
                    }
                    Some(Ok(LlmEvent::ToolCall(_))) => {
                        return Err(ProviderDiagnosticOperationError::InvalidResponse);
                    }
                    Some(Ok(LlmEvent::Finished)) => return Ok(text),
                    None => {
                        // The stream closed without `Finished`: the answer is cut, not complete.
                        self.terminal_acknowledged = true;
                        return Err(ProviderDiagnosticOperationError::Failed(
                            (&LlmError::Transient).into(),
                        ));
                    }
                    Some(Err(error)) => {
                        self.terminal_acknowledged = error.is_terminal_response();
                        return Err(ProviderDiagnosticOperationError::Failed((&error).into()));
                    }
                },
            }
        }
    }

    fn cancel_exact(&mut self) {
        if let Some(cancellation) = &self.cancellation {
            cancellation.cancel();
        }
    }

    async fn await_terminal_acknowledgement(&mut self) -> bool {
        // `LlmProvider` has no provider-specific cancellation acknowledgement seam. Dropping a
        // Rust stream is not evidence that its remote operation has terminated, so timeout must
        // retain (quarantine) this exact capacity rather than release it optimistically.
        self.terminal_acknowledged
    }

    fn quarantine_exact(&mut self) {
        // There is no reusable native worker behind this direct provider stream. The service
        // retains the exact runtime capacity permit in its quarantine set.
    }
}

fn ensure_tokio_runtime() -> Result<(), LlmStartError> {
    tokio::runtime::Handle::try_current()
        .map(drop)
        .map_err(|_| LlmStartError::NoTokioRuntime)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod limit_tests;
