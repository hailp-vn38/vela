use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use crate::workers::{
    AdmissionWaitPoll, ProviderRuntimeAdmission, VoiceAdmission, WorkerIdentity,
    WorkerRuntimeConfig,
    retained::{ResettableSession, Retained},
};

use super::{
    DeadlinePurpose, Observation, SlotError, SlotOptions, SlotPhase, SlotRuntime, Termination,
    Transition, WorkerKind,
};

const EVENT_WAIT: Duration = Duration::from_secs(1);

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

struct FakeProvider {
    gate: Option<Gate>,
    settle_gate: Option<Gate>,
    fail_open: bool,
    after_emit: Option<mpsc::Sender<()>>,
}

struct FakeSession {
    gate: Option<Gate>,
    settle_gate: Option<Gate>,
    after_emit: Option<mpsc::Sender<()>>,
}

impl ResettableSession for FakeSession {
    type Error = ();

    fn reset_retained(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

trait FakeSessionApi: ResettableSession<Error = ()> {
    fn gate(&mut self, settle: bool) -> Option<Gate>;
    fn after_emit(&mut self) -> Option<mpsc::Sender<()>>;
}

impl FakeSessionApi for FakeSession {
    fn gate(&mut self, settle: bool) -> Option<Gate> {
        if settle {
            self.settle_gate.clone()
        } else {
            self.gate.clone()
        }
    }

    fn after_emit(&mut self) -> Option<mpsc::Sender<()>> {
        self.after_emit.clone()
    }
}

impl ResettableSession for Retained<dyn FakeSessionApi> {
    type Error = ();

    fn reset_retained(&mut self) -> Result<(), Self::Error> {
        self.reset_session()
    }
}

impl FakeSessionApi for Retained<dyn FakeSessionApi> {
    fn gate(&mut self, settle: bool) -> Option<Gate> {
        self.session_mut().gate(settle)
    }

    fn after_emit(&mut self) -> Option<mpsc::Sender<()>> {
        self.session_mut().after_emit()
    }
}

#[derive(Clone, Copy)]
struct FakeKind;

#[derive(Clone, Copy, Debug)]
enum FakeCommand {
    Push,
    Settle,
    Close,
    Panic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FakeEvent {
    Opened(WorkerIdentity),
    Progress(WorkerIdentity),
    Settled(WorkerIdentity),
    Closed(WorkerIdentity),
    Failed(WorkerIdentity),
    TimedOut(DeadlinePurpose, WorkerIdentity),
}

impl WorkerKind for FakeKind {
    type Provider = FakeProvider;
    type Session = dyn FakeSessionApi;
    type Error = ();
    type Command = FakeCommand;
    type Event = FakeEvent;

    const THREAD_NAME: &'static str = "fake-native";
    const SUBSYSTEM: &'static str = "test.fake";
    const POOL_DEGRADED_EVENT: &'static str = "fake_pool_degraded";

    fn open(provider: &Self::Provider) -> Result<Box<Self::Session>, Self::Error> {
        if provider.fail_open {
            return Err(());
        }
        Ok(Box::new(FakeSession {
            gate: provider.gate.clone(),
            settle_gate: provider.settle_gate.clone(),
            after_emit: provider.after_emit.clone(),
        }))
    }

    fn warmup(_: &mut Self::Session) -> Result<(), Self::Error> {
        Ok(())
    }

    fn retained_session(session: Retained<Self::Session>) -> Box<Self::Session> {
        Box::new(session)
    }

    fn transition(command: &Self::Command, phase: SlotPhase) -> Transition {
        match command {
            FakeCommand::Push if phase == SlotPhase::Active => Transition::Keep,
            FakeCommand::Push => Transition::Reject,
            FakeCommand::Settle if phase == SlotPhase::Active => {
                Transition::Arm(DeadlinePurpose::Settle)
            }
            FakeCommand::Settle => Transition::Reject,
            FakeCommand::Panic => Transition::Keep,
            FakeCommand::Close => Transition::Arm(DeadlinePurpose::Cleanup),
        }
    }

    fn observe(event: &Self::Event) -> Observation {
        match event {
            FakeEvent::Settled(_) => Observation::Settled,
            FakeEvent::Closed(_) | FakeEvent::Failed(_) => Observation::Released,
            _ => Observation::None,
        }
    }

    fn identity(event: &Self::Event) -> &WorkerIdentity {
        match event {
            FakeEvent::Opened(identity)
            | FakeEvent::Progress(identity)
            | FakeEvent::Settled(identity)
            | FakeEvent::Closed(identity)
            | FakeEvent::Failed(identity)
            | FakeEvent::TimedOut(_, identity) => identity,
        }
    }

    fn opened(identity: WorkerIdentity) -> Self::Event {
        FakeEvent::Opened(identity)
    }

    fn failed(identity: WorkerIdentity) -> Self::Event {
        FakeEvent::Failed(identity)
    }

    fn timed_out(purpose: DeadlinePurpose, identity: WorkerIdentity) -> Self::Event {
        FakeEvent::TimedOut(purpose, identity)
    }

    fn run(
        session: &mut Self::Session,
        identity: &WorkerIdentity,
        commands: &mpsc::Receiver<Self::Command>,
        emit: &mut dyn FnMut(Self::Event) -> bool,
    ) -> Termination<Self::Event> {
        while let Ok(command) = commands.recv() {
            match command {
                FakeCommand::Push => {
                    if let Some(gate) = session.gate(false) {
                        gate.wait();
                    }
                    if !emit(FakeEvent::Progress(identity.clone())) {
                        return Termination::Silent;
                    }
                    if let Some(after_emit) = session.after_emit() {
                        after_emit.send(()).unwrap();
                    }
                }
                FakeCommand::Settle => {
                    if let Some(gate) = session.gate(true) {
                        gate.wait();
                    }
                    if !emit(FakeEvent::Settled(identity.clone())) {
                        return Termination::Silent;
                    }
                }
                FakeCommand::Panic => panic!("fake native panic"),
                FakeCommand::Close => {
                    if let Some(gate) = session.gate(false) {
                        gate.wait();
                    }
                    return Termination::Immediate(FakeEvent::Closed(identity.clone()));
                }
            }
        }
        Termination::Silent
    }
}

fn config() -> WorkerRuntimeConfig {
    WorkerRuntimeConfig {
        max_workers: 1,
        voice_reserved_capacity: 1,
        command_capacity: 1,
        final_timeout: Duration::from_secs(5),
        cleanup_grace: Duration::from_secs(5),
    }
}

fn short_deadline_config() -> WorkerRuntimeConfig {
    WorkerRuntimeConfig {
        final_timeout: Duration::from_millis(35),
        cleanup_grace: Duration::from_millis(35),
        ..config()
    }
}

fn on_demand(provider: FakeProvider) -> SlotRuntime<FakeKind> {
    on_demand_with_config(provider, config())
}

fn on_demand_with_config(
    provider: FakeProvider,
    config: WorkerRuntimeConfig,
) -> SlotRuntime<FakeKind> {
    SlotRuntime::new_on_demand(
        Arc::new(provider),
        config,
        ProviderRuntimeAdmission::new(1, 1),
    )
}

fn retained(provider: FakeProvider) -> SlotRuntime<FakeKind> {
    SlotRuntime::new_retained(
        Arc::new(provider),
        config(),
        ProviderRuntimeAdmission::new(1, 1),
    )
    .unwrap()
}

fn provider() -> FakeProvider {
    FakeProvider {
        gate: None,
        settle_gate: None,
        fail_open: false,
        after_emit: None,
    }
}

fn identity(session: &str, generation: u64) -> WorkerIdentity {
    WorkerIdentity::new(session, generation, 7)
}

fn open(runtime: &SlotRuntime<FakeKind>, identity: WorkerIdentity) -> SlotLeaseRef {
    let deadline = Instant::now() + EVENT_WAIT;
    let permit = loop {
        if let Ok(permit) = runtime.admit_voice() {
            break permit;
        }
        assert!(
            Instant::now() < deadline,
            "worker capacity did not become available"
        );
        thread::yield_now();
    };
    SlotLeaseRef(
        runtime
            .open_with(
                identity,
                SlotOptions {
                    permit: Some(permit),
                    ..SlotOptions::default()
                },
            )
            .unwrap(),
    )
}

#[derive(Clone, Copy)]
struct SlotLeaseRef(super::SlotLease);

fn next_event(
    runtime: &SlotRuntime<FakeKind>,
    events: &mut tokio::sync::mpsc::Receiver<FakeEvent>,
) -> FakeEvent {
    let deadline = Instant::now() + EVENT_WAIT;
    loop {
        runtime.supervise_pending();
        if let Ok(event) = events.try_recv() {
            return event;
        }
        assert!(
            Instant::now() < deadline,
            "event did not reach the session mailbox"
        );
        thread::yield_now();
    }
}

fn next_for(runtime: &SlotRuntime<FakeKind>, lease: SlotLeaseRef, command: FakeCommand) {
    runtime.send(lease.0, command).unwrap();
}

#[test]
fn released_events_remove_only_live_slots() {
    let runtime = on_demand(provider());
    let mut events = runtime.register_session("release");
    let lease = open(&runtime, identity("release", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Close);
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    let second_lease = open(&runtime, identity("release", 2));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, second_lease, FakeCommand::Close);
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));

    let failed_runtime = on_demand(FakeProvider {
        fail_open: true,
        ..provider()
    });
    let mut failed_events = failed_runtime.register_session("failed");
    let _ = open(&failed_runtime, identity("failed", 1));
    assert!(matches!(
        next_event(&failed_runtime, &mut failed_events),
        FakeEvent::Failed(_)
    ));
    let second_lease = open(&failed_runtime, identity("failed", 2));
    assert!(matches!(
        next_event(&failed_runtime, &mut failed_events),
        FakeEvent::Failed(_)
    ));
    let _ = second_lease;
}

/// The slot is freed by the ending native thread, which may lag its terminal event a little.
fn assert_reclaimed(runtime: &SlotRuntime<FakeKind>) {
    let deadline = Instant::now() + EVENT_WAIT;
    while !runtime.unload_ready() {
        assert!(
            Instant::now() < deadline,
            "quarantined slot was not reclaimed"
        );
        thread::yield_now();
    }
    assert!(runtime.admit_voice().is_ok());
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn quarantine_keeps_capacity_until_the_native_thread_ends() {
    let (gate, entered, release) = Gate::new();
    let runtime = on_demand_with_config(
        FakeProvider {
            gate: Some(gate),
            ..provider()
        },
        short_deadline_config(),
    );
    let mut events = runtime.register_session("quarantine");
    let lease = open(&runtime, identity("quarantine", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Close);
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::TimedOut(DeadlinePurpose::Cleanup, _)
    ));
    assert!(matches!(
        runtime.admit_voice(),
        Err(crate::workers::ProviderAdmissionError::Capacity)
    ));
    assert!(!runtime.unload_ready());
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    assert_reclaimed(&runtime);
}

#[test]
fn retained_terminal_is_dispatched_after_native_thread_and_permit_release() {
    let runtime = retained(provider());
    let mut events = runtime.register_session("retained");
    let lease = open(&runtime, identity("retained", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Close);
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    assert!(!runtime.work_pending());
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn stale_terminal_identity_releases_the_slot_after_route_removal() {
    let runtime = on_demand(provider());
    let mut events = runtime.register_session("stale");
    let lease = open(&runtime, identity("stale", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    runtime.unregister_session("stale");
    next_for(&runtime, lease, FakeCommand::Close);
    let deadline = Instant::now() + EVENT_WAIT;
    let permit = loop {
        runtime.supervise_pending();
        if let Ok(permit) = runtime.admit_voice() {
            break permit;
        }
        assert!(
            Instant::now() < deadline,
            "stale Released event did not free its slot"
        );
        thread::yield_now();
    };
    let replacement = runtime
        .open_with(
            identity("replacement", 2),
            SlotOptions {
                permit: Some(permit),
                ..SlotOptions::default()
            },
        )
        .unwrap();
    runtime.supervise_pending();
    runtime.send(replacement, FakeCommand::Close).unwrap();
    let deadline = Instant::now() + EVENT_WAIT;
    while !runtime.shutdown_acknowledged() {
        runtime.supervise_pending();
        assert!(
            Instant::now() < deadline,
            "replacement slot did not release"
        );
        thread::yield_now();
    }
}

#[test]
fn full_mailbox_does_not_block_supervisor_dispatch() {
    let (emitted_tx, emitted_rx) = mpsc::channel();
    let runtime = on_demand(FakeProvider {
        after_emit: Some(emitted_tx),
        ..provider()
    });
    let mut events = runtime.register_session("full");
    let lease = open(&runtime, identity("full", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    runtime.send(lease.0, FakeCommand::Push).unwrap();
    emitted_rx.recv_timeout(EVENT_WAIT).unwrap();
    runtime.supervise_pending();
    assert_eq!(events.capacity(), 0);

    runtime.send(lease.0, FakeCommand::Push).unwrap();
    emitted_rx.recv_timeout(EVENT_WAIT).unwrap();
    let runtime = Arc::new(runtime);
    let supervisor_runtime = Arc::clone(&runtime);
    let (done_tx, done_rx) = mpsc::channel();
    let supervisor = thread::spawn(move || {
        supervisor_runtime.supervise_pending();
        done_tx.send(()).unwrap();
    });
    done_rx.recv_timeout(EVENT_WAIT).unwrap();
    supervisor.join().unwrap();
}

#[test]
fn invalid_phase_is_rejected_and_queue_full_does_not_change_phase() {
    let (gate, entered, release) = Gate::new();
    let (settle_gate, settle_entered, settle_release) = Gate::new();
    let runtime = on_demand(FakeProvider {
        gate: Some(gate),
        settle_gate: Some(settle_gate),
        ..provider()
    });
    let mut events = runtime.register_session("phase");
    let lease = open(&runtime, identity("phase", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));

    runtime.send(lease.0, FakeCommand::Push).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    runtime.send(lease.0, FakeCommand::Push).unwrap();
    assert!(matches!(
        runtime.send(lease.0, FakeCommand::Settle),
        Err(SlotError::QueueFull)
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Progress(_)
    ));
    entered.recv_timeout(EVENT_WAIT).unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Progress(_)
    ));
    runtime.send(lease.0, FakeCommand::Push).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    runtime.send(lease.0, FakeCommand::Settle).unwrap();
    assert!(matches!(
        runtime.send(lease.0, FakeCommand::Push),
        Err(SlotError::UnknownLease)
    ));
    release.send(()).unwrap();
    settle_entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Progress(_)
    ));
    settle_release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Settled(_)
    ));
    assert!(runtime.send(lease.0, FakeCommand::Push).is_ok());
    entered.recv_timeout(EVENT_WAIT).unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Progress(_)
    ));
    runtime.send(lease.0, FakeCommand::Close).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
}

#[test]
fn settle_timeout_quarantines_the_slot() {
    let (gate, entered, release) = Gate::new();
    let runtime = on_demand_with_config(
        FakeProvider {
            settle_gate: Some(gate),
            ..provider()
        },
        short_deadline_config(),
    );
    let mut events = runtime.register_session("settle-timeout");
    let lease = open(&runtime, identity("settle-timeout", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    runtime.send(lease.0, FakeCommand::Settle).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::TimedOut(DeadlinePurpose::Settle, _)
    ));
    assert!(matches!(
        runtime.send(lease.0, FakeCommand::Push),
        Err(SlotError::UnknownLease)
    ));
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Settled(_)
    ));
    assert!(!runtime.shutdown_acknowledged());
}

#[test]
fn background_slot_never_emits_supervised_timeout() {
    let (gate, entered, release) = Gate::new();
    let runtime = on_demand(FakeProvider {
        gate: Some(gate),
        ..provider()
    });
    let mut events = runtime.register_session("background");
    let lease = runtime
        .open_with(
            identity("background", 1),
            SlotOptions {
                permit: Some(runtime.admit_voice().unwrap()),
                supervised_deadlines: false,
                ..SlotOptions::default()
            },
        )
        .unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    runtime.send(lease, FakeCommand::Close).unwrap();
    entered.recv_timeout(EVENT_WAIT).unwrap();
    thread::sleep(Duration::from_millis(70));
    runtime.supervise_pending();
    assert!(events.try_recv().is_err());
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
}

#[test]
fn shutdown_closes_admission_before_releasing_retained_pool() {
    let runtime = retained(provider());
    let mut events = runtime.register_session("shutdown");
    let lease = open(&runtime, identity("shutdown", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    let now = Instant::now();
    let mut waiting = match runtime
        .admission
        .admit_voice(now, now + Duration::from_secs(1))
    {
        VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("occupied slot should create a wait"),
    };
    assert!(!runtime.shutdown_acknowledged());
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        AdmissionWaitPoll::Refused
    ));
    assert!(runtime.admit_voice().is_err());

    runtime.send(lease.0, FakeCommand::Close).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn command_after_quarantine_cannot_rearm_the_slot() {
    let (settle_gate, entered, release) = Gate::new();
    let runtime = on_demand_with_config(
        FakeProvider {
            settle_gate: Some(settle_gate),
            ..provider()
        },
        // Room for both the late `Settled` and `Closed` in the session mailbox.
        WorkerRuntimeConfig {
            command_capacity: 4,
            ..short_deadline_config()
        },
    );
    let mut events = runtime.register_session("sticky");
    let lease = open(&runtime, identity("sticky", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Settle);
    entered.recv_timeout(EVENT_WAIT).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::TimedOut(DeadlinePurpose::Settle, _)
    ));
    // A cleanup command on a quarantined slot must not replace quarantine with a deadline.
    next_for(&runtime, lease, FakeCommand::Close);
    release.send(()).unwrap();
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Settled(_)
    ));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    assert_reclaimed(&runtime);
}

#[test]
fn a_panicked_on_demand_worker_fails_its_operation_and_frees_the_slot() {
    let runtime = on_demand(provider());
    let mut events = runtime.register_session("panic");
    let lease = open(&runtime, identity("panic", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Panic);
    assert_eq!(
        next_event(&runtime, &mut events),
        FakeEvent::Failed(identity("panic", 1))
    );

    let lease = open(&runtime, identity("panic", 2));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Close);
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Closed(_)
    ));
    assert!(shutdown_within_wait(&runtime));
}

#[test]
fn a_panicked_retained_worker_marks_the_pool_unhealthy_and_can_unload() {
    let runtime = retained(provider());
    let mut events = runtime.register_session("panic");
    let lease = open(&runtime, identity("panic", 1));
    assert!(matches!(
        next_event(&runtime, &mut events),
        FakeEvent::Opened(_)
    ));
    next_for(&runtime, lease, FakeCommand::Panic);
    assert_eq!(
        next_event(&runtime, &mut events),
        FakeEvent::Failed(identity("panic", 1))
    );

    assert!(!runtime.health_flags()[0].load(std::sync::atomic::Ordering::Acquire));
    assert!(runtime.pool().unwrap().take().is_none());
    assert!(shutdown_within_wait(&runtime));
}

fn shutdown_within_wait(runtime: &SlotRuntime<FakeKind>) -> bool {
    let deadline = Instant::now() + EVENT_WAIT;
    while Instant::now() < deadline {
        if runtime.shutdown_acknowledged() {
            return true;
        }
        thread::yield_now();
    }
    false
}
