use std::{
    thread,
    time::{Duration, Instant},
};

use vela_server::workers::{AsrWorkerEvent, AsrWorkerRuntime, VadWorkerEvent, VadWorkerRuntime};

const EVENT_WAIT: Duration = Duration::from_secs(1);

#[allow(dead_code)]
pub fn next_asr(
    runtime: &AsrWorkerRuntime,
    events: &mut tokio::sync::mpsc::Receiver<AsrWorkerEvent>,
) -> AsrWorkerEvent {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        runtime.supervise_pending();
        if let Ok(event) = events.try_recv() {
            return event;
        }
        assert!(
            Instant::now() < deadline,
            "ASR event did not reach its session mailbox"
        );
        thread::yield_now();
    }
}

#[allow(dead_code)]
pub fn next_vad(
    runtime: &VadWorkerRuntime,
    events: &mut tokio::sync::mpsc::Receiver<VadWorkerEvent>,
) -> VadWorkerEvent {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        runtime.supervise_pending();
        if let Ok(event) = events.try_recv() {
            return event;
        }
        assert!(
            Instant::now() < deadline,
            "VAD event did not reach its session mailbox"
        );
        thread::yield_now();
    }
}
