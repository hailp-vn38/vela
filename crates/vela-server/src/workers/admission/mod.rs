//! Atomic shared-capacity admission for Voice and diagnostic workloads.

use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

static NEXT_ADMISSION_TICKET: AtomicU64 = AtomicU64::new(1);

/// Workload class for provider capacity admission.
///
/// `Diagnostic` and `Background` share the `diagnostic` counter and the capacity
/// outside the Voice reservation. When `total == 1`, only `Diagnostic` may share
/// the idle slot with Voice; `Background` always respects the reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderWorkloadClass {
    Voice,
    Diagnostic,
    Background,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProviderAdmissionError {
    #[error("provider capacity is exhausted")]
    Capacity,
}

#[derive(Clone)]
pub struct ProviderRuntimeAdmission {
    states: Vec<Arc<Mutex<State>>>,
    owned_states: Vec<Arc<Mutex<State>>>,
}
struct State {
    total: usize,
    reserved_voice: usize,
    voice: usize,
    diagnostic: usize,
    idle: Arc<tokio::sync::Notify>,
    waiting_voice: BTreeSet<u64>,
    closed: bool,
}

pub enum VoiceAdmission {
    Admitted(ProviderCapacityPermit),
    Waiting(AdmissionWait),
    Refused,
}

/// Poll result of an [`AdmissionWait`].
pub enum AdmissionWaitPoll {
    Admitted(ProviderCapacityPermit),
    Pending,
    Refused,
}

/// Nonblocking result when a Voice operation starts behind a bounded Admission Wait.
///
/// `Refused` is a Capacity Refusal: Provider Capacity could not be obtained, immediately or
/// within the wait. `Failed` means the runtime could not start the operation for another reason
/// (no async runtime, unknown stream, unhealthy worker), so it is not counted as a refusal.
pub enum VoiceStart<Started, Wait> {
    Started(Started),
    Waiting(Box<Wait>),
    Refused,
    Failed,
}

/// Poll result of a Voice operation waiting on Provider Capacity; variants mirror [`VoiceStart`].
pub enum VoiceStartPoll<Started> {
    Started(Started),
    Pending,
    Refused,
    Failed,
}

pub struct AdmissionWait {
    admission: ProviderRuntimeAdmission,
    ticket: u64,
    started_at: Instant,
    deadline: Instant,
    finished: bool,
}

pub struct ProviderCapacityPermit {
    admission: ProviderRuntimeAdmission,
    workload: ProviderWorkloadClass,
}

impl ProviderRuntimeAdmission {
    /// Static eligibility, independent of current contention in composed quotas.
    pub(crate) fn has_background_capacity(&self) -> bool {
        self.states.iter().all(|state| {
            let state = state.lock().expect("provider admission poisoned");
            state.total > state.reserved_voice
        })
    }
    /// Work owned by this view. Composed global counters may include other views.
    /// For a composed view, the minimum is its effective logical quota usage;
    /// summing would count the same admitted work once per underlying quota.
    pub(crate) fn view_usage(&self) -> usize {
        self.states
            .iter()
            .map(|state| {
                let state = state.lock().expect("provider admission poisoned");
                state.voice + state.diagnostic
            })
            .min()
            .unwrap_or(0)
    }
    /// Physical work across all composed quotas. Each underlying quota contributes
    /// its own admitted work, so summing reflects total physical capacity in use.
    pub(crate) fn active_work(&self) -> usize {
        self.states
            .iter()
            .map(|state| {
                let state = state.lock().expect("provider admission poisoned");
                state.voice + state.diagnostic
            })
            .sum()
    }
    pub(crate) async fn wait_until_idle(&self) {
        loop {
            let waiters = {
                let mut waiters = Vec::with_capacity(self.states.len());
                for state in &self.states {
                    let state = state.lock().expect("provider admission poisoned");
                    let used = state.voice + state.diagnostic;
                    if used == 0 {
                        return;
                    }
                    waiters.push(Box::pin(Arc::clone(&state.idle).notified_owned()));
                }
                waiters
            };
            if waiters.is_empty() {
                return;
            }
            let _ = futures_util::future::select_all(waiters).await;
        }
    }
    pub fn new(total: usize, reserved_voice: usize) -> Self {
        assert!(total > 0 && reserved_voice > 0 && reserved_voice <= total);
        let state = Arc::new(Mutex::new(State {
            total,
            reserved_voice,
            voice: 0,
            diagnostic: 0,
            idle: Arc::new(tokio::sync::Notify::new()),
            waiting_voice: BTreeSet::new(),
            closed: false,
        }));
        Self {
            states: vec![Arc::clone(&state)],
            owned_states: vec![state],
        }
    }
    pub(crate) fn composed(&self, other: &Self) -> Self {
        let mut states = self.states.clone();
        states.extend(other.states.iter().cloned());
        states.sort_by_key(|state| Arc::as_ptr(state) as usize);
        states.dedup_by(|a, b| Arc::ptr_eq(a, b));
        Self {
            states,
            // Closing a composed runtime view must not close shared quotas borrowed from
            // another runtime. Only the state owned by this admission handle is closed.
            owned_states: self.owned_states.clone(),
        }
    }
    /// Prevents future admissions through this runtime's owned quota. Composed views still
    /// observe the closure because they share the same State, without closing borrowed quotas.
    pub(crate) fn close(&self) {
        for state in &self.owned_states {
            state.lock().expect("provider admission poisoned").closed = true;
        }
    }
    pub fn admit_voice(&self, now: Instant, deadline: Instant) -> VoiceAdmission {
        let mut states: Vec<_> = self
            .states
            .iter()
            .map(|state| state.lock().expect("provider admission poisoned"))
            .collect();
        if states.iter().any(|state| state.closed) {
            return VoiceAdmission::Refused;
        }
        let available = states
            .iter()
            .all(|state| state.voice + state.diagnostic < state.total);
        let queue_is_empty = states.iter().all(|state| state.waiting_voice.is_empty());
        if available && queue_is_empty {
            for state in &mut states {
                state.voice += 1;
            }
            return VoiceAdmission::Admitted(ProviderCapacityPermit {
                admission: self.clone(),
                workload: ProviderWorkloadClass::Voice,
            });
        }
        if now >= deadline {
            return VoiceAdmission::Refused;
        }

        let ticket = NEXT_ADMISSION_TICKET.fetch_add(1, Ordering::Relaxed);
        for state in &mut states {
            state.waiting_voice.insert(ticket);
        }
        VoiceAdmission::Waiting(AdmissionWait {
            admission: self.clone(),
            ticket,
            started_at: now,
            deadline,
            finished: false,
        })
    }
    pub fn try_admit(
        &self,
        workload: ProviderWorkloadClass,
    ) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let mut states: Vec<_> = self
            .states
            .iter()
            .map(|state| state.lock().expect("provider admission poisoned"))
            .collect();
        // W2: a pending Admission Wait outranks Diagnostic and Background work. Voice callers
        // that have not moved to `admit_voice` (ASR, VAD, Speaker) keep their fail-fast check.
        let voice_is_waiting = workload != ProviderWorkloadClass::Voice
            && states.iter().any(|state| !state.waiting_voice.is_empty());
        if states.iter().any(|state| state.closed)
            || voice_is_waiting
            || states.iter().any(|state| {
                let used = state.voice + state.diagnostic;
                match workload {
                    ProviderWorkloadClass::Voice => used >= state.total,
                    // A single worker must remain testable while idle; both workloads share its slot.
                    ProviderWorkloadClass::Diagnostic if state.total == 1 => used >= state.total,
                    ProviderWorkloadClass::Diagnostic => used >= state.total - state.reserved_voice,
                    ProviderWorkloadClass::Background => used >= state.total - state.reserved_voice,
                }
            })
        {
            return Err(ProviderAdmissionError::Capacity);
        }
        for state in &mut states {
            match workload {
                ProviderWorkloadClass::Voice => state.voice += 1,
                ProviderWorkloadClass::Diagnostic => state.diagnostic += 1,
                ProviderWorkloadClass::Background => state.diagnostic += 1,
            }
        }
        Ok(ProviderCapacityPermit {
            admission: self.clone(),
            workload,
        })
    }
}
impl Drop for ProviderCapacityPermit {
    fn drop(&mut self) {
        for state in &self.admission.states {
            let mut state = state.lock().expect("provider admission poisoned");
            match self.workload {
                ProviderWorkloadClass::Voice => state.voice -= 1,
                ProviderWorkloadClass::Diagnostic => state.diagnostic -= 1,
                ProviderWorkloadClass::Background => state.diagnostic -= 1,
            }
            if state.voice + state.diagnostic == 0 {
                state.idle.notify_waiters();
            }
        }
    }
}

impl AdmissionWait {
    /// Milliseconds since the wait began, saturated for logs and metrics.
    pub fn waited_ms(&self, now: Instant) -> u64 {
        u64::try_from(now.saturating_duration_since(self.started_at).as_millis())
            .unwrap_or(u64::MAX)
    }

    pub fn poll(&mut self, now: Instant) -> AdmissionWaitPoll {
        if self.finished {
            return AdmissionWaitPoll::Refused;
        }
        let mut states: Vec<_> = self
            .admission
            .states
            .iter()
            .map(|state| state.lock().expect("provider admission poisoned"))
            .collect();
        if states.iter().any(|state| state.closed) || now >= self.deadline {
            for state in &mut states {
                state.waiting_voice.remove(&self.ticket);
            }
            self.finished = true;
            return AdmissionWaitPoll::Refused;
        }
        let is_first_on_every_quota = states
            .iter()
            .all(|state| state.waiting_voice.first() == Some(&self.ticket));
        let available_on_every_quota = states
            .iter()
            .all(|state| state.voice + state.diagnostic < state.total);
        if !is_first_on_every_quota || !available_on_every_quota {
            return AdmissionWaitPoll::Pending;
        }
        for state in &mut states {
            state.waiting_voice.remove(&self.ticket);
            state.voice += 1;
        }
        self.finished = true;
        AdmissionWaitPoll::Admitted(ProviderCapacityPermit {
            admission: self.admission.clone(),
            workload: ProviderWorkloadClass::Voice,
        })
    }
}

impl Drop for AdmissionWait {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        for state in &self.admission.states {
            state
                .lock()
                .expect("provider admission poisoned")
                .waiting_voice
                .remove(&self.ticket);
        }
    }
}

#[cfg(test)]
mod tests;
