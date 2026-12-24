#[path = "common/worker_runtime_harness.rs"]
mod worker_runtime_harness;

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use worker_runtime_harness::{next_asr, next_vad};

const EVENT_WAIT: Duration = Duration::from_secs(1);

use vela_server::{
    audio::PcmF32Mono,
    providers::{
        AsrError, AsrEvent, AsrProvider, AsrResult, AsrSession, VadError, VadInput, VadProbability,
        VadProvider, VadSession,
    },
    workers::{
        AsrCommand, AsrWorkerError, AsrWorkerEvent, AsrWorkerRuntime, SessionSourcing,
        TtsWorkerError, TtsWorkerRuntime, VadCaptureCycleId, VadCommand, VadWorkerError,
        VadWorkerEvent, VadWorkerRuntime, WorkerIdentity, WorkerRuntimeConfig,
    },
};

fn identity(session: &str, generation: u64) -> WorkerIdentity {
    WorkerIdentity::new(session, generation, 7)
}

fn config() -> WorkerRuntimeConfig {
    WorkerRuntimeConfig {
        max_workers: 1,
        voice_reserved_capacity: 1,
        command_capacity: 2,
        final_timeout: Duration::from_millis(35),
        cleanup_grace: Duration::from_millis(35),
    }
}

#[test]
fn explicit_runtime_constructors_report_invalid_configuration() {
    let mut invalid = config();
    invalid.max_workers = 0;

    assert!(matches!(
        AsrWorkerRuntime::on_demand(
            Arc::new(ScriptedAsr {
                behavior: AsrBehavior::Normal,
                gate: None,
            }),
            invalid.clone()
        ),
        Err(AsrWorkerError::InvalidConfig(_))
    ));
    assert!(matches!(
        AsrWorkerRuntime::retained(
            Arc::new(ScriptedAsr {
                behavior: AsrBehavior::Normal,
                gate: None,
            }),
            invalid.clone(),
        ),
        Err(AsrWorkerError::InvalidConfig(_))
    ));
    assert!(matches!(
        VadWorkerRuntime::on_demand(
            Arc::new(ScriptedVad {
                behavior: VadBehavior::Normal,
                gate: None,
            }),
            invalid.clone()
        ),
        Err(VadWorkerError::InvalidConfig(_))
    ));
    assert!(matches!(
        VadWorkerRuntime::retained(
            Arc::new(ScriptedVad {
                behavior: VadBehavior::Normal,
                gate: None,
            }),
            invalid.clone(),
        ),
        Err(VadWorkerError::InvalidConfig(_))
    ));
    assert!(matches!(
        TtsWorkerRuntime::retained(
            Arc::new(vela_server::providers::tts::UnavailableTts),
            invalid,
        ),
        Err(TtsWorkerError::InvalidConfig)
    ));
}

#[test]
fn explicit_sourcing_reports_the_terminal_event_mode() {
    let on_demand_asr = AsrWorkerRuntime::on_demand(
        Arc::new(ScriptedAsr {
            behavior: AsrBehavior::Normal,
            gate: None,
        }),
        config(),
    )
    .expect("valid on-demand ASR config");
    let retained_asr = AsrWorkerRuntime::retained(
        Arc::new(ScriptedAsr {
            behavior: AsrBehavior::Normal,
            gate: None,
        }),
        config(),
    )
    .expect("valid retained ASR config");
    let on_demand_vad = VadWorkerRuntime::on_demand(
        Arc::new(ScriptedVad {
            behavior: VadBehavior::Normal,
            gate: None,
        }),
        config(),
    )
    .expect("valid on-demand VAD config");
    let retained_vad = VadWorkerRuntime::retained(
        Arc::new(ScriptedVad {
            behavior: VadBehavior::Normal,
            gate: None,
        }),
        config(),
    )
    .expect("valid retained VAD config");

    assert_eq!(on_demand_asr.session_sourcing(), SessionSourcing::OnDemand);
    assert_eq!(retained_asr.session_sourcing(), SessionSourcing::Retained);
    assert_eq!(on_demand_vad.session_sourcing(), SessionSourcing::OnDemand);
    assert_eq!(retained_vad.session_sourcing(), SessionSourcing::Retained);
}

#[derive(Clone)]
struct Gate {
    entered: mpsc::Sender<()>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
}

impl Gate {
    fn new() -> (Self, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        (
            Self {
                entered: entered_tx,
                release: Arc::new(Mutex::new(release_rx)),
            },
            entered_rx,
            release_tx,
        )
    }

    fn wait(&self) {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
    }
}

#[derive(Clone, Copy)]
enum AsrBehavior {
    Normal,
    FailFinish,
    BlockCancel,
    BlockPush,
}

struct ScriptedAsr {
    behavior: AsrBehavior,
    gate: Option<Gate>,
}

impl AsrProvider for ScriptedAsr {
    fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        Ok(Box::new(ScriptedAsrSession {
            behavior: self.behavior,
            gate: self.gate.clone(),
        }))
    }
}

struct ScriptedAsrSession {
    behavior: AsrBehavior,
    gate: Option<Gate>,
}

impl AsrSession for ScriptedAsrSession {
    fn push_pcm(&mut self, _: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        if matches!(self.behavior, AsrBehavior::BlockPush) {
            self.gate.as_ref().unwrap().wait();
        }
        Ok(Vec::new())
    }

    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        if matches!(self.behavior, AsrBehavior::FailFinish) {
            Err(AsrError::Failed("scripted finish failure".into()))
        } else {
            Ok(AsrResult::new("final"))
        }
    }

    fn cancel(&mut self) {
        if matches!(self.behavior, AsrBehavior::BlockCancel) {
            self.gate.as_ref().unwrap().wait();
        }
    }

    fn reset(&mut self) -> Result<(), AsrError> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum VadBehavior {
    Normal,
    FailPush,
    FailReset,
    BlockReset,
    BlockClose,
    BlockPush,
}

struct ScriptedVad {
    behavior: VadBehavior,
    gate: Option<Gate>,
}

impl VadProvider for ScriptedVad {
    fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
        Ok(Box::new(ScriptedVadSession {
            behavior: self.behavior,
            gate: self.gate.clone(),
            resets: 0,
        }))
    }

    fn adapter(&self) -> &'static str {
        "scripted"
    }
}

struct ScriptedVadSession {
    behavior: VadBehavior,
    gate: Option<Gate>,
    resets: usize,
}

impl VadSession for ScriptedVadSession {
    fn push(&mut self, input: VadInput) -> Result<VadProbability, VadError> {
        if matches!(self.behavior, VadBehavior::BlockPush) {
            self.gate.as_ref().unwrap().wait();
        }
        if matches!(self.behavior, VadBehavior::FailPush) {
            return Err(VadError::Failed("scripted push failure".into()));
        }
        Ok(VadProbability {
            start_sample: input.start_sample,
            end_sample: input.start_sample + 512,
            probability: 0.25,
        })
    }

    fn reset(&mut self) -> Result<(), VadError> {
        if matches!(self.behavior, VadBehavior::BlockReset) {
            self.gate.as_ref().unwrap().wait();
        }
        self.resets += 1;
        if matches!(self.behavior, VadBehavior::FailReset) && self.resets > 1 {
            return Err(VadError::Failed("scripted reset failure".into()));
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), VadError> {
        if matches!(self.behavior, VadBehavior::BlockClose) {
            self.gate.as_ref().unwrap().wait();
        }
        Ok(())
    }
}

fn asr(behavior: AsrBehavior, gate: Option<Gate>, retained: bool) -> AsrWorkerRuntime {
    let provider = Arc::new(ScriptedAsr { behavior, gate });
    if retained {
        AsrWorkerRuntime::retained(provider, config()).unwrap()
    } else {
        AsrWorkerRuntime::on_demand(provider, config())
            .expect("valid test worker runtime configuration")
    }
}

fn vad(behavior: VadBehavior, gate: Option<Gate>, retained: bool) -> VadWorkerRuntime {
    let provider = Arc::new(ScriptedVad { behavior, gate });
    if retained {
        VadWorkerRuntime::retained(provider, config()).unwrap()
    } else {
        VadWorkerRuntime::on_demand(provider, config())
            .expect("valid test worker runtime configuration")
    }
}

#[test]
fn asr_final_failed_and_cancelled_acknowledgements_release_slots() {
    for (behavior, command, terminal) in [
        (AsrBehavior::Normal, AsrCommand::Finish, 0),
        (AsrBehavior::FailFinish, AsrCommand::Finish, 1),
        (AsrBehavior::Normal, AsrCommand::Cancel, 2),
    ] {
        let runtime = asr(behavior, None, false);
        let mut events = runtime.register_session("owner");
        let lease = runtime.open(identity("owner", terminal)).unwrap();
        assert!(matches!(
            next_asr(&runtime, &mut events),
            AsrWorkerEvent::Opened { .. }
        ));
        runtime.send(lease, command).unwrap();
        let event = next_asr(&runtime, &mut events);
        assert!(matches!(
            (terminal, event),
            (0, AsrWorkerEvent::Final { .. })
                | (1, AsrWorkerEvent::Failed { .. })
                | (2, AsrWorkerEvent::Cancelled { .. })
        ));
        let deadline = Instant::now() + EVENT_WAIT;
        let mut reopened = false;
        while Instant::now() < deadline {
            runtime.supervise_pending();
            if runtime.open(identity("owner", 20 + terminal)).is_ok() {
                reopened = true;
                break;
            }
            thread::yield_now();
        }
        assert!(reopened, "ASR Released event did not free its slot");
    }
}

#[test]
fn vad_closed_and_failed_acknowledgements_release_slots() {
    for (behavior, command, failed) in [
        (VadBehavior::Normal, VadCommand::Close, false),
        (
            VadBehavior::FailPush,
            VadCommand::Push {
                cycle: VadCaptureCycleId::new(1),
                pcm: PcmF32Mono::new(vec![0.0; 960], 16_000),
            },
            true,
        ),
    ] {
        let runtime = vad(behavior, None, false);
        let mut events = runtime.register_session("owner");
        let lease = runtime
            .open(identity("owner", if failed { 1 } else { 0 }))
            .unwrap();
        assert!(matches!(
            next_vad(&runtime, &mut events),
            VadWorkerEvent::Opened { .. }
        ));
        runtime.send(lease, command).unwrap();
        assert!(matches!(
            (failed, next_vad(&runtime, &mut events)),
            (false, VadWorkerEvent::Closed { .. }) | (true, VadWorkerEvent::Failed { .. })
        ));
        let deadline = Instant::now() + EVENT_WAIT;
        let mut reopened = false;
        while Instant::now() < deadline {
            runtime.supervise_pending();
            if runtime
                .open(identity("owner", if failed { 31 } else { 30 }))
                .is_ok()
            {
                reopened = true;
                break;
            }
            thread::yield_now();
        }
        assert!(reopened, "VAD Released event did not free its slot");
    }
}

#[test]
fn stale_terminal_events_release_asr_and_vad_slots_after_session_unregistration() {
    let asr_runtime = asr(AsrBehavior::Normal, None, false);
    let mut asr_events = asr_runtime.register_session("stale-asr");
    let asr_lease = asr_runtime.open(identity("stale-asr", 1)).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Opened { .. }
    ));
    asr_runtime.unregister_session("stale-asr");
    asr_runtime.send(asr_lease, AsrCommand::Cancel).unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while asr_runtime.open(identity("replacement", 2)).is_err() {
        asr_runtime.supervise_pending();
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }

    let vad_runtime = vad(VadBehavior::Normal, None, false);
    let mut vad_events = vad_runtime.register_session("stale-vad");
    let vad_lease = vad_runtime.open(identity("stale-vad", 1)).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Opened { .. }
    ));
    vad_runtime.unregister_session("stale-vad");
    vad_runtime.send(vad_lease, VadCommand::Close).unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while vad_runtime.open(identity("replacement", 2)).is_err() {
        vad_runtime.supervise_pending();
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
}

#[test]
fn retained_asr_cancel_and_vad_close_acknowledge_only_after_capacity_is_reusable() {
    let asr_runtime = asr(AsrBehavior::Normal, None, true);
    let mut asr_events = asr_runtime.register_session("retained-asr");
    let lease = asr_runtime.open(identity("retained-asr", 1)).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Opened { .. }
    ));
    asr_runtime.send(lease, AsrCommand::Cancel).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Cancelled { .. }
    ));
    assert!(asr_runtime.open(identity("retained-asr", 2)).is_ok());

    let vad_runtime = vad(VadBehavior::Normal, None, true);
    let mut vad_events = vad_runtime.register_session("retained-vad");
    let lease = vad_runtime.open(identity("retained-vad", 1)).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Opened { .. }
    ));
    vad_runtime.send(lease, VadCommand::Close).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Closed { .. }
    ));
    assert!(vad_runtime.open(identity("retained-vad", 2)).is_ok());
}

#[test]
fn retained_vad_reset_failure_marks_pool_unhealthy_without_replacement() {
    let runtime = vad(VadBehavior::FailReset, None, true);
    let mut events = runtime.register_session("unhealthy-vad");
    let lease = runtime.open(identity("unhealthy-vad", 1)).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Opened { .. }
    ));
    runtime.send(lease, VadCommand::Close).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Failed { .. }
    ));
    assert!(matches!(
        runtime.open(identity("unhealthy-vad", 2)),
        Err(VadWorkerError::Capacity)
    ));
}

#[test]
fn quarantined_slots_are_reclaimed_once_the_native_work_ends() {
    let (asr_gate, asr_entered, asr_release) = Gate::new();
    let asr_runtime = asr(AsrBehavior::BlockCancel, Some(asr_gate), false);
    let mut asr_events = asr_runtime.register_session("quarantined-asr");
    let lease = asr_runtime.open(identity("quarantined-asr", 1)).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Opened { .. }
    ));
    asr_runtime.send(lease, AsrCommand::Cancel).unwrap();
    asr_entered.recv_timeout(EVENT_WAIT).unwrap();
    let timeout = next_asr(&asr_runtime, &mut asr_events);
    assert!(matches!(timeout, AsrWorkerEvent::CleanupTimedOut { .. }));
    asr_release.send(()).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Cancelled { .. }
    ));
    let asr_reuse_deadline = Instant::now() + EVENT_WAIT;
    while asr_runtime.open(identity("replacement", 2)).is_err() {
        assert!(
            Instant::now() < asr_reuse_deadline,
            "slot was not reclaimed"
        );
        thread::yield_now();
    }

    let (vad_gate, vad_entered, vad_release) = Gate::new();
    let vad_runtime = vad(VadBehavior::BlockClose, Some(vad_gate), false);
    let mut vad_events = vad_runtime.register_session("quarantined-vad");
    let lease = vad_runtime.open(identity("quarantined-vad", 1)).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Opened { .. }
    ));
    vad_runtime.send(lease, VadCommand::Close).unwrap();
    vad_entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::CleanupTimedOut { .. }
    ));
    vad_release.send(()).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Closed { .. }
    ));
    let vad_reuse_deadline = Instant::now() + EVENT_WAIT;
    while vad_runtime.open(identity("replacement", 2)).is_err() {
        assert!(
            Instant::now() < vad_reuse_deadline,
            "slot was not reclaimed"
        );
        thread::yield_now();
    }

    let (gate, entered, release) = Gate::new();
    let runtime = asr(AsrBehavior::BlockCancel, Some(gate), true);
    let mut events = runtime.register_session("retained-quarantined-asr");
    let lease = runtime
        .open(identity("retained-quarantined-asr", 1))
        .unwrap();
    assert!(matches!(
        next_asr(&runtime, &mut events),
        AsrWorkerEvent::Opened { .. }
    ));
    runtime.send(lease, AsrCommand::Cancel).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_asr(&runtime, &mut events),
        AsrWorkerEvent::CleanupTimedOut { .. }
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_asr(&runtime, &mut events),
        AsrWorkerEvent::Cancelled { .. }
    ));
    let deadline = Instant::now() + EVENT_WAIT;
    while runtime.open(identity("replacement", 3)).is_err() {
        assert!(Instant::now() < deadline, "slot was not reclaimed");
        thread::yield_now();
    }

    let (gate, entered, release) = Gate::new();
    let runtime = vad(VadBehavior::BlockClose, Some(gate), true);
    let mut events = runtime.register_session("retained-quarantined-vad");
    let lease = runtime
        .open(identity("retained-quarantined-vad", 1))
        .unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Opened { .. }
    ));
    runtime.send(lease, VadCommand::Close).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::CleanupTimedOut { .. }
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Closed { .. }
    ));
    let deadline = Instant::now() + EVENT_WAIT;
    while runtime.open(identity("replacement", 3)).is_err() {
        assert!(Instant::now() < deadline, "slot was not reclaimed");
        thread::yield_now();
    }
}

#[test]
fn invalid_phase_pushes_are_rejected_and_queue_full_does_not_arm_finish_or_reset() {
    let (asr_gate, asr_entered, asr_release) = Gate::new();
    let mut runtime_config = config();
    runtime_config.command_capacity = 1;
    let asr_runtime = AsrWorkerRuntime::on_demand(
        Arc::new(ScriptedAsr {
            behavior: AsrBehavior::BlockPush,
            gate: Some(asr_gate),
        }),
        runtime_config,
    )
    .expect("valid test worker runtime configuration");
    let mut asr_events = asr_runtime.register_session("phase-asr");
    let lease = asr_runtime.open(identity("phase-asr", 1)).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Opened { .. }
    ));
    let pcm = PcmF32Mono::new(vec![0.0; 960], 16_000);
    asr_runtime
        .send(lease, AsrCommand::Push(pcm.clone()))
        .unwrap();
    asr_entered.recv_timeout(EVENT_WAIT).unwrap();
    asr_runtime
        .send(lease, AsrCommand::Push(pcm.clone()))
        .unwrap();
    assert!(matches!(
        asr_runtime.send(lease, AsrCommand::Finish),
        Err(AsrWorkerError::QueueFull)
    ));
    asr_release.send(()).unwrap();
    asr_entered.recv_timeout(EVENT_WAIT).unwrap();
    asr_release.send(()).unwrap();
    asr_runtime
        .send(lease, AsrCommand::Push(pcm.clone()))
        .unwrap();
    asr_entered.recv_timeout(EVENT_WAIT).unwrap();
    asr_runtime.send(lease, AsrCommand::Finish).unwrap();
    asr_release.send(()).unwrap();
    assert!(matches!(
        next_asr(&asr_runtime, &mut asr_events),
        AsrWorkerEvent::Final { .. }
    ));
    assert!(matches!(
        asr_runtime.send(
            lease,
            AsrCommand::Push(PcmF32Mono::new(vec![0.0; 1], 16_000))
        ),
        Err(AsrWorkerError::UnknownLease)
    ));

    let vad_runtime = vad(VadBehavior::Normal, None, false);
    let mut vad_events = vad_runtime.register_session("phase-vad");
    let lease = vad_runtime.open(identity("phase-vad", 1)).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Opened { .. }
    ));
    vad_runtime
        .send(
            lease,
            VadCommand::Reset {
                cycle: VadCaptureCycleId::new(1),
            },
        )
        .unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::ResetDone { .. }
    ));
    vad_runtime
        .send(
            lease,
            VadCommand::Push {
                cycle: VadCaptureCycleId::new(1),
                pcm: PcmF32Mono::new(vec![0.0; 960], 16_000),
            },
        )
        .unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Probability { .. }
    ));
    vad_runtime.send(lease, VadCommand::Close).unwrap();
    assert!(matches!(
        next_vad(&vad_runtime, &mut vad_events),
        VadWorkerEvent::Closed { .. }
    ));
    assert!(matches!(
        vad_runtime.send(
            lease,
            VadCommand::Reset {
                cycle: VadCaptureCycleId::new(2)
            }
        ),
        Err(VadWorkerError::UnknownLease)
    ));
}

#[test]
fn vad_push_is_rejected_while_reset_is_pending() {
    let (gate, entered, release) = Gate::new();
    let runtime = vad(VadBehavior::BlockReset, Some(gate), false);
    let mut events = runtime.register_session("phase-vad-reset");
    let lease = runtime.open(identity("phase-vad-reset", 1)).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Opened { .. }
    ));
    let cycle = VadCaptureCycleId::new(1);
    runtime.send(lease, VadCommand::Reset { cycle }).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        runtime.send(lease, VadCommand::Reset { cycle }),
        Err(VadWorkerError::UnknownLease)
    ));
    assert!(matches!(
        runtime.send(
            lease,
            VadCommand::Push {
                cycle,
                pcm: PcmF32Mono::new(vec![0.0; 960], 16_000),
            }
        ),
        Err(VadWorkerError::UnknownLease)
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::ResetDone { .. }
    ));
    runtime.send(lease, VadCommand::Close).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Closed { .. }
    ));
}

#[test]
fn vad_queue_full_does_not_arm_reset_or_change_the_active_phase() {
    let (gate, entered, release) = Gate::new();
    let mut runtime_config = config();
    runtime_config.command_capacity = 1;
    let runtime = VadWorkerRuntime::on_demand(
        Arc::new(ScriptedVad {
            behavior: VadBehavior::BlockPush,
            gate: Some(gate),
        }),
        runtime_config,
    )
    .expect("valid test worker runtime configuration");
    let mut events = runtime.register_session("phase-vad-full");
    let lease = runtime.open(identity("phase-vad-full", 1)).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Opened { .. }
    ));
    let cycle = VadCaptureCycleId::new(1);
    let pcm = PcmF32Mono::new(vec![0.0; 960], 16_000);
    runtime
        .send(
            lease,
            VadCommand::Push {
                cycle,
                pcm: pcm.clone(),
            },
        )
        .unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    runtime
        .send(
            lease,
            VadCommand::Push {
                cycle,
                pcm: pcm.clone(),
            },
        )
        .unwrap();
    assert!(matches!(
        runtime.send(lease, VadCommand::Reset { cycle }),
        Err(VadWorkerError::QueueFull)
    ));
    release.send(()).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    // The mailbox holds one event: take the first before the second push may finish.
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Probability { .. }
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Probability { .. }
    ));
    runtime
        .send(lease, VadCommand::Push { cycle, pcm })
        .unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        next_vad(&runtime, &mut events),
        VadWorkerEvent::Probability { .. }
    ));
}

#[test]
fn full_session_mailbox_does_not_block_supervision() {
    let runtime = vad(VadBehavior::Normal, None, false);
    let events = runtime.register_session("full-mailbox");
    let lease = runtime.open(identity("full-mailbox", 1)).unwrap();
    runtime
        .send(
            lease,
            VadCommand::Push {
                cycle: VadCaptureCycleId::new(1),
                pcm: PcmF32Mono::new(vec![0.0; 960], 16_000),
            },
        )
        .unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        runtime.supervise_pending();
        if events.capacity() == 0 {
            break;
        }
        thread::yield_now();
    }
    assert_eq!(
        events.capacity(),
        0,
        "fixture must fill the session mailbox"
    );
    runtime
        .send(
            lease,
            VadCommand::Push {
                cycle: VadCaptureCycleId::new(1),
                pcm: PcmF32Mono::new(vec![0.0; 960], 16_000),
            },
        )
        .unwrap();

    let (done_tx, done_rx) = mpsc::channel();
    let runtime = Arc::new(runtime);
    let supervisor_runtime = Arc::clone(&runtime);
    let supervisor = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_millis(50);
        while Instant::now() < deadline {
            supervisor_runtime.supervise_pending();
            thread::yield_now();
        }
        done_tx.send(()).unwrap();
    });
    done_rx.recv_timeout(EVENT_WAIT).unwrap();
    supervisor.join().unwrap();
}

/// Refuses an utterance past its limit like the offline providers do, and works after a reset.
struct CappedAsr {
    samples: usize,
}

impl AsrSession for CappedAsr {
    fn push_pcm(&mut self, pcm: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        self.samples += pcm.samples().len();
        if self.samples > 32_000 {
            return Err(AsrError::Utterance("too long".into()));
        }
        Ok(Vec::new())
    }

    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        Ok(AsrResult::new(self.samples.to_string()))
    }

    fn cancel(&mut self) {}

    fn reset(&mut self) -> Result<(), AsrError> {
        self.samples = 0;
        Ok(())
    }
}

struct CappedAsrProvider;

impl AsrProvider for CappedAsrProvider {
    fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        Ok(Box::new(CappedAsr { samples: 0 }))
    }
}

#[test]
fn an_utterance_that_fails_on_its_own_leaves_the_shared_asr_pool_usable() {
    let runtime = AsrWorkerRuntime::retained(
        Arc::new(CappedAsrProvider),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .unwrap();
    let mut first = runtime.register_session("too-long");
    let lease = runtime.open(identity("too-long", 1)).unwrap();
    assert!(matches!(
        next_asr(&runtime, &mut first),
        AsrWorkerEvent::Opened { .. }
    ));
    runtime
        .send(
            lease,
            AsrCommand::Push(PcmF32Mono::new(vec![0.0; 33_000], 16_000)),
        )
        .unwrap();
    assert!(matches!(
        next_asr(&runtime, &mut first),
        AsrWorkerEvent::Failed { .. }
    ));

    let mut second = runtime.register_session("other-device");
    let lease = runtime
        .open(identity("other-device", 1))
        .expect("another device can still open ASR");
    assert!(matches!(
        next_asr(&runtime, &mut second),
        AsrWorkerEvent::Opened { .. }
    ));
    runtime
        .send(
            lease,
            AsrCommand::Push(PcmF32Mono::new(vec![0.0; 960], 16_000)),
        )
        .unwrap();
    runtime.send(lease, AsrCommand::Finish).unwrap();
    assert!(
        matches!(next_asr(&runtime, &mut second), AsrWorkerEvent::Final { text, .. } if text == "960"),
        "the failed utterance must not leak into the next one"
    );
}
