use super::pool::{await_late_terminal, mark_quarantined, quarantine_slot, release_terminal};
use super::*;

/// Pool workers a background start leaves free for Voice.
const WORKERS_KEPT_FOR_VOICE: usize = 1;

impl TtsWorkerRuntime {
    pub fn begin_stream(&self) -> TtsStreamId {
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        let stream = TtsStreamId(state.next_stream);
        state.next_stream += 1;
        if !state.closed {
            state.streams.insert(
                stream,
                StreamRecord {
                    worker: None,
                    permit: None,
                    binding: self.binding.clone(),
                },
            );
        }
        stream
    }
    pub fn close_stream(&self, stream: TtsStreamId) {
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        let Some(mut record) = state.streams.remove(&stream) else {
            return;
        };
        let Some(worker) = record.worker else { return };
        if state.slots.values().any(|slot| slot.stream == Some(stream)) {
            let slot = state
                .slots
                .values_mut()
                .find(|slot| slot.stream == Some(stream))
                .expect("active stream slot was checked above");
            slot.permit = record.permit.take();
            state.closed_streams.insert(stream);
        } else {
            let worker = &mut state.workers[worker];
            worker.busy = false;
            worker.stream = None;
            worker.reset_pending.store(true, Ordering::Release);
            let _ = worker.command_tx.try_send(WorkerCommand::Reset {
                pending: worker.reset_pending.clone(),
                notify: worker.reset_notify.clone(),
            });
        }
    }
    pub fn start(&self, text: String) -> Result<TtsLease, TtsWorkerError> {
        self.start_internal(None, self.voice_request(text), true)
    }
    pub fn cleanup_grace(&self) -> std::time::Duration {
        self.config.cleanup_grace
    }
    /// Whether `start_background` can ever succeed: the quota and the pool both need room beside
    /// the one Voice keeps. Current contention does not matter here.
    pub fn has_background_capacity(&self) -> bool {
        self.admission.has_background_capacity() && self.config.max_workers > WORKERS_KEPT_FOR_VOICE
    }
    /// One-shot synthesis that never takes the capacity kept for Voice. The permit alone does not
    /// guarantee that, because the pool can be narrower than the quota, so the start is also
    /// refused unless a worker stays free for Voice.
    pub fn start_background(
        &self,
        text: String,
        selection: TtsSelection,
    ) -> Result<TtsLease, TtsWorkerError> {
        let permit = self
            .admission
            .try_admit(ProviderWorkloadClass::Background)
            .map_err(|_| TtsWorkerError::Capacity)?;
        let request = TtsWorkRequest::Voice(TtsSynthesisRequest { text, selection });
        self.start_on_worker(None, request, Some(permit), WORKERS_KEPT_FOR_VOICE)
    }
    pub fn start_in_stream(
        &self,
        stream: TtsStreamId,
        text: String,
    ) -> Result<TtsLease, TtsWorkerError> {
        self.start_internal(Some(stream), self.voice_request(text), true)
    }

    /// Starts a stream segment without blocking the caller. The first segment either starts,
    /// returns an opaque wait, or is refused. Once a stream owns its worker, later segments bypass
    /// admission and reuse the stream's permit (W7), so their errors are never Capacity Refusals.
    /// `deadline == now` keeps the fail-fast behaviour of ADR-0009 without creating a wait.
    pub fn start_in_stream_or_wait(
        &self,
        stream: TtsStreamId,
        text: String,
        now: std::time::Instant,
        deadline: std::time::Instant,
    ) -> TtsStreamStart {
        let stream_has_worker = {
            let state = self.state.lock().expect("TTS worker state poisoned");
            if state.closed {
                // W5: a closed runtime has closed its admission too.
                return TtsStreamStart::Refused;
            }
            match state.streams.get(&stream) {
                Some(record) => record.worker.is_some(),
                None => return TtsStreamStart::Failed,
            }
        };
        let started = |text, permit| match self.start_with_permit(
            Some(stream),
            self.voice_request(text),
            permit,
        ) {
            Ok(lease) => TtsStreamStart::Started(lease),
            Err(_) => TtsStreamStart::Failed,
        };
        if stream_has_worker {
            return started(text, None);
        }
        match self.admission.admit_voice(now, deadline) {
            VoiceAdmission::Refused => TtsStreamStart::Refused,
            VoiceAdmission::Admitted(permit) => started(text, Some(permit)),
            VoiceAdmission::Waiting(admission) => {
                TtsStreamStart::Waiting(Box::new(TtsStreamStartWait {
                    runtime: self.clone(),
                    stream,
                    text: Some(text),
                    admission,
                }))
            }
        }
    }

    pub(super) fn voice_request(&self, text: String) -> TtsWorkRequest {
        TtsWorkRequest::Voice(TtsSynthesisRequest {
            text,
            selection: self.binding.clone(),
        })
    }
    pub(super) fn start_internal(
        &self,
        stream: Option<TtsStreamId>,
        request: TtsWorkRequest,
        reserve_voice_capacity: bool,
    ) -> Result<TtsLease, TtsWorkerError> {
        let reserve_for_stream = match stream {
            Some(stream) => self
                .state
                .lock()
                .expect("TTS worker state poisoned")
                .streams
                .get(&stream)
                .ok_or(TtsWorkerError::UnknownLease)?
                .worker
                .is_none(),
            None => reserve_voice_capacity,
        };
        let permit = (reserve_voice_capacity && reserve_for_stream)
            .then(|| self.admission.try_admit(ProviderWorkloadClass::Voice))
            .transpose()
            .map_err(|_| TtsWorkerError::Capacity)?;
        self.start_with_permit(stream, request, permit)
    }
    pub(super) fn start_with_permit(
        &self,
        stream: Option<TtsStreamId>,
        request: TtsWorkRequest,
        permit: Option<ProviderCapacityPermit>,
    ) -> Result<TtsLease, TtsWorkerError> {
        self.start_on_worker(stream, request, permit, 0)
    }
    /// `keep_free` workers must stay free after a one-shot start, checked under the same lock that
    /// picks the worker.
    fn start_on_worker(
        &self,
        stream: Option<TtsStreamId>,
        request: TtsWorkRequest,
        mut permit: Option<ProviderCapacityPermit>,
        keep_free: usize,
    ) -> Result<TtsLease, TtsWorkerError> {
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        if state.closed {
            return Err(TtsWorkerError::Capacity);
        }
        if stream.is_some_and(|stream| {
            state
                .streams
                .get(&stream)
                .is_some_and(|record| record.worker.is_none())
        }) && permit.is_none()
        {
            return Err(TtsWorkerError::Capacity);
        }
        let worker = match stream {
            Some(stream) => match state
                .streams
                .get(&stream)
                .ok_or(TtsWorkerError::UnknownLease)?
            {
                StreamRecord { binding, .. } if binding != request.selection() => {
                    return Err(TtsWorkerError::BindingMismatch);
                }
                StreamRecord {
                    worker: Some(worker),
                    ..
                } if !state.workers[*worker].busy
                    && !state.workers[*worker].quarantined
                    && state.workers[*worker].healthy.load(Ordering::Acquire) =>
                {
                    *worker
                }
                StreamRecord {
                    worker: Some(_), ..
                } => return Err(TtsWorkerError::Capacity),
                StreamRecord { worker: None, .. } => state
                    .workers
                    .iter()
                    .position(|entry| {
                        !entry.busy
                            // Pinned to another stream, which is only between two segments.
                            && entry.stream.is_none()
                            && !entry.quarantined
                            && entry.healthy.load(Ordering::Acquire)
                    })
                    .ok_or(TtsWorkerError::Capacity)?,
            },
            None => {
                let mut free = state.workers.iter().enumerate().filter(|(_, entry)| {
                    !entry.busy
                        && entry.stream.is_none()
                        && !entry.quarantined
                        && entry.healthy.load(Ordering::Acquire)
                });
                let (worker, _) = free.next().ok_or(TtsWorkerError::Capacity)?;
                if free.count() < keep_free {
                    return Err(TtsWorkerError::Capacity);
                }
                worker
            }
        };
        let lease = TtsLease(state.next);
        state.next += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        let backpressure = Arc::new(BackpressureWaker::default());
        let (events_tx, events_rx) = mpsc::sync_channel(self.config.command_capacity);
        state.workers[worker].busy = true;
        if let Some(stream) = stream {
            state.workers[worker].stream = Some(stream);
            let stream_record = state
                .streams
                .get_mut(&stream)
                .expect("stream checked above");
            if stream_record.worker.is_none() {
                stream_record.worker = Some(worker);
                stream_record.permit = permit.take();
            }
        }
        state.slots.insert(
            lease,
            Slot {
                worker,
                stream,
                cancelled: Arc::clone(&cancelled),
                backpressure: Arc::clone(&backpressure),
                events: Arc::new(Mutex::new(events_rx)),
                deadline: Instant::now() + self.config.final_timeout,
                refresh_on_pcm: matches!(&request, TtsWorkRequest::Voice(_)),
                cleanup_deadline: None,
                quarantined: false,
                cleanup_reported: false,
                permit: if stream.is_none() { permit } else { None },
            },
        );
        let command = state.workers[worker].command_tx.clone();
        if command
            .send(WorkerCommand::Start {
                request,
                cancelled,
                backpressure,
                events: events_tx,
            })
            .is_err()
        {
            release_terminal(&mut state, lease);
            return Err(TtsWorkerError::Capacity);
        }
        Ok(lease)
    }
    pub fn poll(&self, lease: TtsLease) -> Result<Option<TtsWorkerEvent>, TtsWorkerError> {
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        let Some(slot) = state.slots.get_mut(&lease) else {
            return Err(TtsWorkerError::UnknownLease);
        };
        if slot.quarantined {
            return Ok(None);
        }
        if slot
            .cleanup_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
            && !slot.cleanup_reported
        {
            quarantine_slot(&self.state, &mut state, lease);
            return Ok(Some(TtsWorkerEvent::CleanupTimedOut));
        }
        let event = match slot
            .events
            .lock()
            .expect("TTS worker event receiver poisoned")
            .try_recv()
        {
            Ok(event) => {
                slot.backpressure.wake();
                event
            }
            Err(mpsc::TryRecvError::Empty) => {
                if Instant::now() >= slot.deadline && slot.cleanup_deadline.is_none() {
                    slot.cancelled.store(true, Ordering::Release);
                    slot.backpressure.wake();
                    slot.cleanup_deadline = Some(Instant::now() + self.config.cleanup_grace);
                    return Ok(Some(TtsWorkerEvent::TimedOut));
                }
                return Ok(None);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                TtsWorkerEvent::Failed(crate::providers::TtsError::Failed)
            }
        };
        // Voice synthesis is streaming: a long utterance must not be cancelled while
        // it is making progress. Refresh on consumption so bounded-channel/pacing
        // backpressure is not charged as an inference stall. Diagnostics retain their
        // absolute operation budget, and cancellation never extends cleanup grace.
        if matches!(&event, TtsWorkerEvent::Pcm(pcm) if !pcm.samples().is_empty())
            && slot.refresh_on_pcm
            && slot.cleanup_deadline.is_none()
        {
            slot.deadline = Instant::now() + self.config.final_timeout;
        }
        if event.is_terminal() {
            release_terminal(&mut state, lease);
        }
        Ok(Some(event))
    }
    pub fn cancel(&self, lease: TtsLease) -> Result<(), TtsWorkerError> {
        let mut state = self.state.lock().expect("TTS worker state poisoned");
        let slot = state
            .slots
            .get_mut(&lease)
            .ok_or(TtsWorkerError::UnknownLease)?;
        slot.cancelled.store(true, Ordering::Release);
        slot.backpressure.wake();
        slot.cleanup_deadline = Some(Instant::now() + self.config.cleanup_grace);
        Ok(())
    }
    pub fn cancel_and_detach(&self, lease: TtsLease) -> Result<(), TtsWorkerError> {
        self.cancel(lease)?;
        let state = Arc::clone(&self.state);
        let grace = self.config.cleanup_grace;
        thread::spawn(move || {
            let events = state
                .lock()
                .ok()
                .and_then(|state| state.slots.get(&lease).map(|slot| Arc::clone(&slot.events)));
            let Some(events) = events else { return };
            let deadline = Instant::now() + grace;
            let terminal = loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break false;
                }
                match events
                    .lock()
                    .expect("TTS worker event receiver poisoned")
                    .recv_timeout(remaining)
                {
                    Ok(event) if event.is_terminal() => break true,
                    Ok(TtsWorkerEvent::Pcm(_)) => continue,
                    _ => break false,
                }
            };
            let mut guard = state.lock().expect("TTS worker state poisoned");
            if terminal {
                release_terminal(&mut guard, lease);
            } else if mark_quarantined(&mut guard, lease) {
                // This thread already owns the late acknowledgement; keep waiting for it.
                drop(guard);
                await_late_terminal(&state, lease, &events);
            }
        });
        Ok(())
    }
    /// Receipt belongs to the physical worker that owns this lease. Unlike
    /// reset_pending(), unrelated Voice workers cannot delay its acknowledgement.
    #[cfg(test)]
    pub(crate) fn reset_receipt(&self, lease: TtsLease) -> Arc<AtomicBool> {
        let state = self.state.lock().expect("TTS worker state poisoned");
        let slot = state.slots.get(&lease).expect("newly started TTS lease");
        Arc::clone(&state.workers[slot.worker].reset_pending)
    }

    #[cfg(test)]
    pub(crate) fn has_lease(&self, lease: TtsLease) -> bool {
        self.state
            .lock()
            .expect("TTS worker state poisoned")
            .slots
            .contains_key(&lease)
    }

    pub fn active_leases(&self) -> usize {
        self.state
            .lock()
            .expect("TTS worker state poisoned")
            .slots
            .len()
    }
}

impl TtsWorkRequest {
    fn selection(&self) -> &TtsSelection {
        match self {
            Self::Voice(request) | Self::Diagnostic { request, .. } => &request.selection,
        }
    }
}
