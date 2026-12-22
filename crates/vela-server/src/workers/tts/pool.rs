use std::{
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};

use crate::{
    audio::PcmF32Mono,
    providers::{TtsError, TtsProvider, TtsWorker},
};

use super::*;

pub(super) struct TtsPoolOwner(pub(super) Arc<Mutex<State>>);
impl Drop for TtsPoolOwner {
    fn drop(&mut self) {
        if let Ok(state) = self.0.lock() {
            for worker in &state.workers {
                let _ = worker.command_tx.try_send(WorkerCommand::Shutdown);
            }
        }
    }
}
pub(super) fn release_terminal(state: &mut State, lease: TtsLease) {
    let Some(slot) = state.slots.remove(&lease) else {
        return;
    };
    let release = slot.stream.is_none()
        || slot
            .stream
            .is_some_and(|stream| state.closed_streams.remove(&stream));
    let worker = &mut state.workers[slot.worker];
    worker.busy = false;
    if release {
        worker.stream = None;
        worker.reset_pending.store(true, Ordering::Release);
        let _ = worker.command_tx.try_send(WorkerCommand::Reset {
            pending: worker.reset_pending.clone(),
            notify: worker.reset_notify.clone(),
        });
    }
}
/// Marks a slot whose native cleanup missed its grace as quarantined, together with its worker.
/// Returns whether this call quarantined it, so exactly one caller goes on to await the late
/// acknowledgement.
pub(super) fn mark_quarantined(state: &mut State, lease: TtsLease) -> bool {
    let Some(slot) = state.slots.get_mut(&lease) else {
        return false;
    };
    if slot.quarantined {
        return false;
    }
    slot.quarantined = true;
    slot.cleanup_reported = true;
    let worker = slot.worker;
    state.workers[worker].quarantined = true;
    true
}

/// Quarantines a slot and hands its late acknowledgement to a watcher thread.
///
/// Quarantine only means cleanup was not acknowledged in time. Without the watcher the slot would
/// stay in the pool forever, so the pool could never unload and its provider runtime would be
/// quarantined at the next idle drain, refusing every later Voice Session.
pub(super) fn quarantine_slot(shared: &Arc<Mutex<State>>, state: &mut State, lease: TtsLease) {
    if !mark_quarantined(state, lease) {
        return;
    }
    let events = Arc::clone(&state.slots[&lease].events);
    let shared = Arc::clone(shared);
    // A watcher that cannot be spawned leaves the slot quarantined, which is the safe outcome.
    let _ = std::thread::Builder::new()
        .name("tts-reclaim".into())
        .spawn(move || await_late_terminal(&shared, lease, &events));
}

/// Blocks until the native worker ends the quarantined operation, then releases the slot.
///
/// Every PCM chunk is drained and discarded: nobody polls a quarantined slot, and a full event
/// channel would otherwise block the worker's final send and the worker itself.
pub(super) fn await_late_terminal(
    shared: &Mutex<State>,
    lease: TtsLease,
    events: &Mutex<mpsc::Receiver<TtsWorkerEvent>>,
) {
    let acknowledged = loop {
        let received = match events.lock() {
            Ok(receiver) => receiver.recv(),
            Err(_) => return,
        };
        match received {
            Ok(event) if event.is_terminal() => break true,
            Ok(_) => continue,
            // The worker dropped the operation without a terminal event: it has exited.
            Err(_) => break false,
        }
    };
    let Ok(mut state) = shared.lock() else { return };
    let Some(worker) = state
        .slots
        .get(&lease)
        .filter(|slot| slot.quarantined)
        .map(|slot| slot.worker)
    else {
        return;
    };
    release_terminal(&mut state, lease);
    // Only a worker that acknowledged its operation is trusted with new work; an exited one stays
    // out of the pool, but its slot no longer blocks unload.
    if acknowledged {
        state.workers[worker].quarantined = false;
    }
    tracing::info!(
        subsystem = "voice.tts",
        event = "tts_slot_reclaimed",
        worker_reusable = acknowledged,
        "late TTS cleanup acknowledgement released a quarantined slot"
    );
}

pub(super) fn stop_and_join(workers: &mut [WorkerRecord]) -> bool {
    for worker in workers.iter() {
        let _ = worker.command_tx.send(WorkerCommand::Shutdown);
    }
    let mut acknowledged = true;
    for worker in workers.iter_mut() {
        if let Some(thread) = worker.thread.take() {
            acknowledged &= thread.join().is_ok();
        }
    }
    acknowledged
}

pub(super) fn worker_loop(
    provider: Arc<dyn TtsProvider>,
    commands: mpsc::Receiver<WorkerCommand>,
    ready: mpsc::SyncSender<Option<super::super::NativeReadiness>>,
    healthy: Arc<AtomicBool>,
) {
    let started = Instant::now();
    let mut worker = match provider.open_worker() {
        Ok(worker) => worker,
        Err(_) => {
            let _ = ready.send(None);
            return;
        }
    };
    let initialization = started.elapsed();
    let started = Instant::now();
    if worker.warmup().is_err() {
        let _ = ready.send(None);
        return;
    }
    if ready
        .send(Some(super::super::NativeReadiness {
            initialization,
            warmup: started.elapsed(),
        }))
        .is_err()
    {
        return;
    }
    while let Ok(command) = commands.recv() {
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Reset { pending, notify } => {
                let reset = catch_unwind(AssertUnwindSafe(|| worker.reset()));
                let reusable = matches!(reset, Ok(Ok(())));
                if !reusable {
                    healthy.store(false, Ordering::Release);
                    tracing::error!(
                        subsystem = "voice.tts",
                        event = "native_worker_reset_failed",
                        panicked = reset.is_err(),
                        "native TTS worker failed to reset and was retired"
                    );
                }
                pending.store(false, Ordering::Release);
                notify.notify_waiters();
                if !reusable {
                    return retire(worker, &commands);
                }
            }
            WorkerCommand::Start {
                request,
                cancelled,
                backpressure,
                events,
            } => {
                let diagnostic = matches!(&request, TtsWorkRequest::Diagnostic { .. });
                if let TtsWorkRequest::Voice(request) = &request {
                    tracing::info!(
                        subsystem = "voice.tts",
                        event = "tts_synthesis_started",
                        chars = request.text.chars().count(),
                        delivery = "worker",
                        "TTS synthesis input"
                    );
                }
                let started = Instant::now();
                let result = catch_unwind(AssertUnwindSafe(|| match request {
                    TtsWorkRequest::Voice(request) => {
                        worker.synthesize(&request, &cancelled, &mut |pcm| {
                            if cancelled.load(Ordering::Acquire) {
                                return Err(TtsError::Failed);
                            }
                            send_pcm_until_cancelled(&events, &cancelled, &backpressure, pcm)
                        })
                    }
                    TtsWorkRequest::Diagnostic { request, original } => worker
                        .synthesize_diagnostic(&request, &original, &cancelled, &mut |pcm| {
                            if cancelled.load(Ordering::Acquire) {
                                return Err(TtsError::Failed);
                            }
                            send_pcm_until_cancelled(&events, &cancelled, &backpressure, pcm)
                        }),
                }));
                let panicked = result.is_err();
                if panicked {
                    // Lowered before the terminal event, so the freed slot cannot pick this worker.
                    healthy.store(false, Ordering::Release);
                    tracing::error!(
                        subsystem = "voice.tts",
                        event = "native_worker_panicked",
                        "native TTS worker panicked; its operation failed"
                    );
                }
                let result = result.unwrap_or(Err(TtsError::Failed));
                let event = if cancelled.load(Ordering::Acquire) {
                    TtsWorkerEvent::Cancelled
                } else {
                    match result {
                        Ok(()) => TtsWorkerEvent::Finished,
                        Err(error) => TtsWorkerEvent::Failed(error),
                    }
                };
                if !diagnostic {
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    // Failure payloads can contain private voice names or native file paths.
                    let outcome = match &event {
                        TtsWorkerEvent::Finished => "Finished",
                        TtsWorkerEvent::Cancelled => "Cancelled",
                        _ => "Failed",
                    };
                    tracing::info!(
                        subsystem = "voice.tts",
                        event = "tts_synthesis_completed",
                        outcome,
                        elapsed_ms,
                        "TTS synthesis ended"
                    );
                }
                let _ = events.send(event);
                if panicked {
                    return retire(worker, &commands);
                }
            }
        }
    }
}

/// Destroys an unusable native worker and keeps acknowledging resets until shutdown, so the
/// release of its last operation cannot leave the pool pending forever. A panicking destructor
/// still fails the thread's join, so shutdown never reports that cleanup as acknowledged.
fn retire(worker: Box<dyn TtsWorker>, commands: &mpsc::Receiver<WorkerCommand>) {
    let dropped = catch_unwind(AssertUnwindSafe(|| drop(worker)));
    while let Ok(command) = commands.recv() {
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Reset { pending, notify } => {
                pending.store(false, Ordering::Release);
                notify.notify_waiters();
            }
            // Dropping the event sender reports the operation as failed.
            WorkerCommand::Start { .. } => {}
        }
    }
    if let Err(panic) = dropped {
        resume_unwind(panic);
    }
}

fn send_pcm_until_cancelled(
    events: &mpsc::SyncSender<TtsWorkerEvent>,
    cancelled: &AtomicBool,
    backpressure: &BackpressureWaker,
    pcm: PcmF32Mono,
) -> Result<(), TtsError> {
    let mut pending = TtsWorkerEvent::Pcm(pcm);
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        match events.try_send(pending) {
            Ok(()) => return Ok(()),
            Err(mpsc::TrySendError::Full(event)) => {
                pending = event;
                backpressure.wait_for_space(cancelled);
            }
            Err(mpsc::TrySendError::Disconnected(_)) => return Err(TtsError::Failed),
        }
    }
}
