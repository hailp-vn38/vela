//! Shared pinned-worker slot lifecycle for provider-specific worker kinds.

use std::{
    collections::HashMap,
    marker::PhantomData,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use tokio::sync::mpsc as session_mpsc;

use crate::workers::{
    NativeReadiness, ProviderAdmissionError, ProviderCapacityPermit, ProviderRuntimeAdmission,
    ProviderWorkloadClass, Supervised, WorkerIdentity, WorkerRuntimeConfig,
    retained::{ResettableSession, Retained, RetainedPool},
    supervision::{EventSender, RuntimeWaker, SupervisorWaker},
};

#[cfg(test)]
mod tests;

/// The provider-specific seam for a pinned native worker.
pub(in crate::workers) trait WorkerKind: Send + Sync + 'static {
    type Provider: ?Sized + Send + Sync + 'static;
    type Session: ?Sized + ResettableSession<Error = Self::Error> + Send + 'static;
    type Error: Send + 'static;
    type Command: Send + 'static;
    type Event: Clone + Send + 'static;

    const THREAD_NAME: &'static str;
    const SUBSYSTEM: &'static str;
    const POOL_DEGRADED_EVENT: &'static str;

    fn open(provider: &Self::Provider) -> Result<Box<Self::Session>, Self::Error>;
    fn warmup(session: &mut Self::Session) -> Result<(), Self::Error>;
    fn retained_session(session: Retained<Self::Session>) -> Box<Self::Session>;

    fn transition(command: &Self::Command, phase: SlotPhase) -> Transition;
    fn observe(event: &Self::Event) -> Observation;
    fn identity(event: &Self::Event) -> &WorkerIdentity;
    fn opened(identity: WorkerIdentity) -> Self::Event;
    fn failed(identity: WorkerIdentity) -> Self::Event;
    fn timed_out(purpose: DeadlinePurpose, identity: WorkerIdentity) -> Self::Event;

    fn run(
        session: &mut Self::Session,
        identity: &WorkerIdentity,
        commands: &mpsc::Receiver<Self::Command>,
        emit: &mut dyn FnMut(Self::Event) -> bool,
    ) -> Termination<Self::Event>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workers) enum SlotPhase {
    Active,
    Pending {
        deadline: Instant,
        purpose: DeadlinePurpose,
    },
    Quarantined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workers) enum DeadlinePurpose {
    Settle,
    Cleanup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workers) enum Transition {
    Reject,
    Keep,
    Arm(DeadlinePurpose),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workers) enum Observation {
    None,
    Settled,
    Released,
}

pub(in crate::workers) enum Termination<E> {
    Immediate(E),
    Deferred(E),
    Silent,
}

pub(in crate::workers) struct SlotOptions {
    pub permit: Option<ProviderCapacityPermit>,
    pub supervised_deadlines: bool,
    pub completed: Option<Arc<AtomicBool>>,
}

impl Default for SlotOptions {
    fn default() -> Self {
        Self {
            permit: None,
            supervised_deadlines: true,
            completed: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::workers) struct SlotLease(pub(in crate::workers) u64);

#[derive(Debug, thiserror::Error)]
pub(in crate::workers) enum SlotError {
    #[error("worker runtime initialization failed")]
    Initialization,
    #[error("worker capacity is exhausted")]
    Capacity,
    #[error("worker lease is not active")]
    UnknownLease,
    #[error("worker command queue is full")]
    QueueFull,
}

pub(in crate::workers) struct SlotRuntime<K: WorkerKind> {
    provider: Arc<K::Provider>,
    config: WorkerRuntimeConfig,
    state: Arc<Mutex<State<K>>>,
    events_rx: Arc<Mutex<mpsc::Receiver<K::Event>>>,
    events_tx: EventSender<K::Event>,
    waker: RuntimeWaker,
    routes: Arc<Mutex<HashMap<String, session_mpsc::Sender<K::Event>>>>,
    admission: ProviderRuntimeAdmission,
    pool: Option<Arc<RetainedPool<K::Session>>>,
    unload: Arc<Mutex<()>>,
    marker: PhantomData<K>,
}

struct State<K: WorkerKind> {
    threads: super::supervision::NativeThreads,
    next_lease: u64,
    slots: HashMap<SlotLease, Slot<K::Command>>,
}

struct Slot<C> {
    identity: WorkerIdentity,
    command_tx: mpsc::SyncSender<C>,
    phase: SlotPhase,
    _permit: Option<Arc<ProviderCapacityPermit>>,
    supervised_deadlines: bool,
}

impl<K: WorkerKind> Clone for SlotRuntime<K> {
    fn clone(&self) -> Self {
        Self {
            provider: Arc::clone(&self.provider),
            config: self.config.clone(),
            state: Arc::clone(&self.state),
            events_rx: Arc::clone(&self.events_rx),
            events_tx: self.events_tx.clone(),
            waker: self.waker.clone(),
            routes: Arc::clone(&self.routes),
            admission: self.admission.clone(),
            pool: self.pool.clone(),
            unload: Arc::clone(&self.unload),
            marker: PhantomData,
        }
    }
}

impl<K: WorkerKind> SlotRuntime<K> {
    pub(in crate::workers) fn new_on_demand(
        provider: Arc<K::Provider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Self {
        Self::build(provider, config, admission, None)
    }

    pub(in crate::workers) fn new_retained(
        provider: Arc<K::Provider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
    ) -> Result<Self, SlotError> {
        config.validate().map_err(|_| SlotError::Initialization)?;
        let pool = RetainedPool::initialize(
            config.max_workers,
            || K::open(&provider),
            K::warmup,
            K::SUBSYSTEM,
            K::POOL_DEGRADED_EVENT,
        )
        .map_err(|_| SlotError::Initialization)?;
        Ok(Self::build(provider, config, admission, Some(pool)))
    }

    fn build(
        provider: Arc<K::Provider>,
        config: WorkerRuntimeConfig,
        admission: ProviderRuntimeAdmission,
        pool: Option<Arc<RetainedPool<K::Session>>>,
    ) -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        let waker = RuntimeWaker::default();
        Self {
            provider,
            config,
            state: Arc::new(Mutex::new(State {
                threads: Default::default(),
                next_lease: 1,
                slots: HashMap::new(),
            })),
            events_rx: Arc::new(Mutex::new(events_rx)),
            events_tx: EventSender {
                tx: events_tx,
                waker: waker.clone(),
            },
            waker,
            routes: Arc::new(Mutex::new(HashMap::new())),
            admission,
            pool,
            unload: Arc::new(Mutex::new(())),
            marker: PhantomData,
        }
    }

    /// Creates a view with an independent worker-event ingress while sharing lifecycle state.
    /// Background operations poll this ingress directly and must remain invisible to the main
    /// supervisor's event consumer.
    pub(in crate::workers) fn isolated_ingress(&self) -> Self {
        let mut isolated = self.clone();
        let (events_tx, events_rx) = mpsc::channel();
        let waker = RuntimeWaker::default();
        isolated.events_tx = EventSender {
            tx: events_tx,
            waker: waker.clone(),
        };
        isolated.events_rx = Arc::new(Mutex::new(events_rx));
        isolated.waker = waker;
        isolated
    }

    pub(in crate::workers) fn provider(&self) -> &Arc<K::Provider> {
        &self.provider
    }

    pub(in crate::workers) fn pool(&self) -> Option<&Arc<RetainedPool<K::Session>>> {
        self.pool.as_ref()
    }

    pub(in crate::workers) fn has_background_capacity(&self) -> bool {
        self.admission.has_background_capacity()
    }

    pub(in crate::workers) fn runtime_config(&self) -> WorkerRuntimeConfig {
        self.config.clone()
    }

    pub(in crate::workers) fn register_session(
        &self,
        session: &str,
    ) -> session_mpsc::Receiver<K::Event> {
        let (sender, receiver) = session_mpsc::channel(self.config.command_capacity);
        self.routes
            .lock()
            .expect("worker runtime routes poisoned")
            .insert(session.to_owned(), sender);
        receiver
    }

    pub(in crate::workers) fn unregister_session(&self, session: &str) {
        self.routes
            .lock()
            .expect("worker runtime routes poisoned")
            .remove(session);
    }

    pub(in crate::workers) fn open_with(
        &self,
        identity: WorkerIdentity,
        options: SlotOptions,
    ) -> Result<SlotLease, SlotError> {
        let mut state = self.state.lock().expect("worker runtime state poisoned");
        if state.slots.len() >= self.config.max_workers || !state.threads.can_spawn() {
            return Err(SlotError::Capacity);
        }

        let retained = match &self.pool {
            Some(pool) => Some(K::retained_session(pool.take().ok_or(SlotError::Capacity)?)),
            None => None,
        };
        let permit = options.permit.map(Arc::new);
        let thread_permit = permit.clone();
        let lease = SlotLease(state.next_lease);
        state.next_lease += 1;
        let (command_tx, command_rx) = mpsc::sync_channel(self.config.command_capacity);
        state.slots.insert(
            lease,
            Slot {
                identity: identity.clone(),
                command_tx,
                phase: SlotPhase::Active,
                _permit: permit,
                supervised_deadlines: options.supervised_deadlines,
            },
        );

        let provider = Arc::clone(&self.provider);
        let events = self.events_tx.clone();
        let deferred_by_pool = self.pool.is_some();
        let completed = options.completed;
        let spawned = state.threads.execute(K::THREAD_NAME, move |busy_guard| {
            let termination = match retained {
                Some(mut session) => {
                    let mut emit = |event| events.send(event).is_ok();
                    if !emit(K::opened(identity.clone())) {
                        Termination::Silent
                    } else {
                        K::run(&mut *session, &identity, &command_rx, &mut emit)
                    }
                }
                None => match K::open(&provider) {
                    Ok(mut session) => {
                        let mut emit = |event| events.send(event).is_ok();
                        if !emit(K::opened(identity.clone())) {
                            Termination::Silent
                        } else {
                            let termination =
                                K::run(&mut *session, &identity, &command_rx, &mut emit);
                            if deferred_by_pool {
                                termination
                            } else {
                                match termination {
                                    Termination::Immediate(event) => {
                                        let _ = events.send(event);
                                        Termination::Silent
                                    }
                                    termination => termination,
                                }
                            }
                        }
                    }
                    Err(_) => Termination::Immediate(K::failed(identity.clone())),
                },
            };

            let termination = match (deferred_by_pool, termination) {
                (true, Termination::Immediate(event)) => Termination::Deferred(event),
                (_, termination) => termination,
            };
            let deferred = match termination {
                Termination::Immediate(event) => {
                    let _ = events.send(event);
                    None
                }
                Termination::Deferred(event) => Some(event),
                Termination::Silent => None,
            };
            drop(thread_permit);
            busy_guard.finish();
            if let Some(event) = deferred {
                let _ = events.send(event);
            }
            if let Some(completed) = completed {
                completed.store(true, Ordering::Release);
            }
        });
        if !spawned {
            state.slots.remove(&lease);
            return Err(SlotError::Capacity);
        }
        Ok(lease)
    }

    pub(in crate::workers) fn admit_diagnostic(
        &self,
    ) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let state = self.state.lock().expect("worker runtime state poisoned");
        if state.threads.is_closed() {
            return Err(ProviderAdmissionError::Capacity);
        }
        self.admission.try_admit(ProviderWorkloadClass::Diagnostic)
    }

    pub(in crate::workers) fn admit_voice(
        &self,
    ) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let state = self.state.lock().expect("worker runtime state poisoned");
        if state.threads.is_closed() {
            return Err(ProviderAdmissionError::Capacity);
        }
        self.admission.try_admit(ProviderWorkloadClass::Voice)
    }

    pub(in crate::workers) fn admit_background(
        &self,
    ) -> Result<ProviderCapacityPermit, ProviderAdmissionError> {
        let state = self.state.lock().expect("worker runtime state poisoned");
        if state.threads.is_closed() {
            return Err(ProviderAdmissionError::Capacity);
        }
        self.admission.try_admit(ProviderWorkloadClass::Background)
    }

    pub(in crate::workers) fn send(
        &self,
        lease: SlotLease,
        command: K::Command,
    ) -> Result<(), SlotError> {
        let mut state = self.state.lock().expect("worker runtime state poisoned");
        let slot = state.slots.get_mut(&lease).ok_or(SlotError::UnknownLease)?;
        let transition = K::transition(&command, slot.phase);
        if transition == Transition::Reject {
            return Err(SlotError::UnknownLease);
        }
        slot.command_tx
            .try_send(command)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => SlotError::QueueFull,
                mpsc::TrySendError::Disconnected(_) => SlotError::UnknownLease,
            })?;
        if let Transition::Arm(purpose) = transition {
            let timeout = match purpose {
                DeadlinePurpose::Settle => self.config.final_timeout,
                DeadlinePurpose::Cleanup => self.config.cleanup_grace,
            };
            slot.phase = SlotPhase::Pending {
                deadline: Instant::now() + timeout,
                purpose,
            };
            self.waker.wake();
        }
        Ok(())
    }

    pub(in crate::workers) fn quarantine(&self, lease: SlotLease) {
        if let Some(slot) = self
            .state
            .lock()
            .expect("worker runtime state poisoned")
            .slots
            .get_mut(&lease)
        {
            slot.phase = SlotPhase::Quarantined;
        }
    }

    pub(in crate::workers) fn attach_supervisor(&self, waker: &Arc<SupervisorWaker>) {
        self.waker.register(waker);
    }

    pub(in crate::workers) fn next_timeout_deadline(&self) -> Option<Instant> {
        let mut state = self.state.lock().expect("worker runtime state poisoned");
        if state.slots.is_empty() {
            state.threads.reap();
            return None;
        }
        state
            .slots
            .values()
            .filter_map(|slot| match slot.phase {
                SlotPhase::Pending { deadline, .. } if slot.supervised_deadlines => Some(deadline),
                _ => None,
            })
            .min()
    }

    #[allow(dead_code)]
    pub(in crate::workers) fn try_recv(&self) -> Option<K::Event> {
        let event = self
            .events_rx
            .lock()
            .expect("worker runtime events poisoned")
            .try_recv()
            .ok()?;
        self.observe(&event);
        Some(event)
    }

    #[allow(dead_code)]
    pub(in crate::workers) fn recv_timeout(&self, timeout: Duration) -> Option<K::Event> {
        let event = self
            .events_rx
            .lock()
            .expect("worker runtime events poisoned")
            .recv_timeout(timeout)
            .ok()?;
        self.observe(&event);
        Some(event)
    }

    /// Deterministic test driver that routes every event through the session mailbox.
    /// It is safe alongside `WorkerSupervisor` and is the supported driver outside production.
    pub(in crate::workers) fn supervise_pending(&self) {
        while let Ok(event) = self
            .events_rx
            .lock()
            .expect("worker runtime events poisoned")
            .try_recv()
        {
            self.dispatch(event);
        }
        while let Some(event) = self.reap_timeouts() {
            self.dispatch(event);
        }
    }

    pub(in crate::workers) fn reap_timeouts(&self) -> Option<K::Event> {
        let mut state = self.state.lock().expect("worker runtime state poisoned");
        let now = Instant::now();
        for slot in state.slots.values_mut() {
            let Some(identity) = (match slot.phase {
                SlotPhase::Pending { deadline, purpose }
                    if slot.supervised_deadlines && deadline <= now =>
                {
                    Some((slot.identity.clone(), purpose))
                }
                _ => None,
            }) else {
                continue;
            };
            slot.phase = SlotPhase::Quarantined;
            return Some(K::timed_out(identity.1, identity.0));
        }
        None
    }

    fn observe(&self, event: &K::Event) {
        let mut state = self.state.lock().expect("worker runtime state poisoned");
        match K::observe(event) {
            Observation::None => {}
            Observation::Settled => {
                if let Some(slot) = state
                    .slots
                    .values_mut()
                    .find(|slot| slot.identity == *K::identity(event))
                    && matches!(
                        slot.phase,
                        SlotPhase::Pending {
                            purpose: DeadlinePurpose::Settle,
                            ..
                        }
                    )
                {
                    slot.phase = SlotPhase::Active;
                }
            }
            Observation::Released => {
                let lease = state.slots.iter().find_map(|(lease, slot)| {
                    (slot.identity == *K::identity(event)).then_some(*lease)
                });
                if let Some(lease) = lease
                    && !matches!(
                        state.slots.get(&lease).map(|slot| slot.phase),
                        Some(SlotPhase::Quarantined)
                    )
                {
                    state.slots.remove(&lease);
                    if state.slots.is_empty() {
                        state.threads.reap();
                    }
                }
            }
        }
    }

    fn dispatch(&self, event: K::Event) {
        self.observe(&event);
        let session = K::identity(&event).session();
        let route = self
            .routes
            .lock()
            .expect("worker runtime routes poisoned")
            .get(session)
            .cloned();
        if let Some(route) = route {
            let _ = route.try_send(event);
        }
    }

    pub(in crate::workers) fn shutdown_acknowledged(&self) -> bool {
        let _unload = self.unload.lock().expect("worker runtime unload poisoned");
        let acknowledged = {
            let mut state = self.state.lock().expect("worker runtime state poisoned");
            state.threads.close() && state.slots.is_empty() && self.admission.active_work() == 0
        };
        if acknowledged && let Some(pool) = &self.pool {
            pool.shutdown();
        }
        acknowledged
    }

    pub(in crate::workers) fn logical_view(&self, quota: ProviderRuntimeAdmission) -> Self {
        let mut view = self.clone();
        view.admission = quota.composed(&self.admission);
        view
    }

    pub(in crate::workers) fn readiness(&self) -> NativeReadiness {
        self.pool
            .as_ref()
            .map(|pool| pool.readiness())
            .unwrap_or_default()
    }

    pub(in crate::workers) fn health_flags(&self) -> Vec<Arc<AtomicBool>> {
        self.pool.iter().map(|pool| pool.health_flag()).collect()
    }

    pub(in crate::workers) fn work_pending(&self) -> bool {
        self.admission.view_usage() != 0
    }

    pub(in crate::workers) async fn wait_idle(&self) {
        self.admission.wait_until_idle().await;
    }
}

impl<K: WorkerKind> Supervised for SlotRuntime<K> {
    fn attach_supervisor(&self, waker: &Arc<SupervisorWaker>) {
        SlotRuntime::<K>::attach_supervisor(self, waker);
    }

    fn supervise_pending(&self) {
        SlotRuntime::<K>::supervise_pending(self);
    }

    fn next_timeout_deadline(&self) -> Option<Instant> {
        SlotRuntime::<K>::next_timeout_deadline(self)
    }
}
