use std::{
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

mod native_threads;
#[cfg(test)]
mod tests;

use crate::workers::{AsrWorkerRuntime, Supervised, VadWorkerRuntime};
pub(in crate::workers) use native_threads::NativeThreads;

#[derive(Clone)]
pub(in crate::workers) struct EventSender<T> {
    pub(in crate::workers) tx: mpsc::Sender<T>,
    pub(in crate::workers) waker: RuntimeWaker,
}

impl<T> EventSender<T> {
    pub(in crate::workers) fn send(&self, event: T) -> Result<(), mpsc::SendError<T>> {
        let result = self.tx.send(event);
        if result.is_ok() {
            self.waker.wake();
        }
        result
    }
}

#[derive(Default)]
pub(in crate::workers) struct SupervisorWaker {
    pending: Mutex<bool>,
    condvar: Condvar,
}

impl SupervisorWaker {
    pub(in crate::workers) fn wake(&self) {
        let mut pending = self
            .pending
            .lock()
            .expect("worker supervisor waker poisoned");
        *pending = true;
        self.condvar.notify_one();
    }

    fn wait_timeout(&self, timeout: Option<Duration>) {
        let mut pending = self
            .pending
            .lock()
            .expect("worker supervisor waker poisoned");
        if !*pending {
            match timeout {
                Some(duration) if !duration.is_zero() => {
                    let (guard, _) = self
                        .condvar
                        .wait_timeout(pending, duration)
                        .expect("worker supervisor waker poisoned");
                    pending = guard;
                }
                Some(_) => {}
                None => {
                    pending = self
                        .condvar
                        .wait(pending)
                        .expect("worker supervisor waker poisoned");
                }
            }
        }
        *pending = false;
    }
}

#[derive(Clone, Default)]
pub(in crate::workers) struct RuntimeWaker {
    listeners: Arc<Mutex<Vec<Weak<SupervisorWaker>>>>,
}

impl RuntimeWaker {
    pub(in crate::workers) fn register(&self, waker: &Arc<SupervisorWaker>) {
        let mut listeners = self.listeners.lock().expect("runtime waker poisoned");
        listeners.retain(|entry| entry.strong_count() > 0);
        let weak = Arc::downgrade(waker);
        if !listeners.iter().any(|entry| entry.ptr_eq(&weak)) {
            listeners.push(weak);
        }
    }

    pub(in crate::workers) fn wake(&self) {
        let mut listeners = self.listeners.lock().expect("runtime waker poisoned");
        listeners.retain(|entry| match entry.upgrade() {
            Some(waker) => {
                waker.wake();
                true
            }
            None => false,
        });
    }
}

/// Sole production driver for worker event routing and timeout quarantine.
/// Weak observations allow the runtime manager to own retention and unload.
/// The resource remains owned by its manager while native cleanup is pending.
pub struct WorkerSupervisor {
    stopping: Arc<AtomicBool>,
    waker: Arc<SupervisorWaker>,
    runtimes: Arc<Mutex<Vec<Weak<dyn Supervised>>>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl WorkerSupervisor {
    pub fn start(asr: Arc<AsrWorkerRuntime>, vad: Arc<VadWorkerRuntime>) -> Self {
        Self::start_many(vec![asr], vec![vad])
    }

    pub fn start_many(asr: Vec<Arc<AsrWorkerRuntime>>, vad: Vec<Arc<VadWorkerRuntime>>) -> Self {
        let runtimes = asr
            .into_iter()
            .map(|runtime| runtime.supervised_core())
            .chain(vad.into_iter().map(|runtime| runtime.supervised_core()))
            .collect();
        Self::start_supervised(runtimes)
    }

    fn start_supervised(runtimes: Vec<Arc<dyn Supervised>>) -> Self {
        let stopping = Arc::new(AtomicBool::new(false));
        let waker = Arc::new(SupervisorWaker::default());
        for runtime in &runtimes {
            runtime.attach_supervisor(&waker);
        }
        waker.wake();
        let thread_stopping = Arc::clone(&stopping);
        let thread_waker = Arc::clone(&waker);
        let runtimes = Arc::new(Mutex::new(runtimes.iter().map(Arc::downgrade).collect()));
        let thread_runtimes = Arc::clone(&runtimes);
        let thread = thread::spawn(move || {
            while !thread_stopping.load(Ordering::Acquire) {
                let live_runtimes = live(&thread_runtimes);
                for runtime in &live_runtimes {
                    runtime.supervise_pending();
                }
                let mut next_deadline: Option<Instant> = None;
                for runtime in &live_runtimes {
                    if let Some(deadline) = runtime.next_timeout_deadline() {
                        next_deadline =
                            Some(next_deadline.map_or(deadline, |current| current.min(deadline)));
                    }
                }
                if thread_stopping.load(Ordering::Acquire) {
                    break;
                }
                let timeout = next_deadline
                    .map(|deadline| deadline.saturating_duration_since(Instant::now()));
                thread_waker.wait_timeout(timeout);
            }
        });
        Self {
            stopping,
            waker,
            runtimes,
            thread: Some(thread),
        }
    }

    pub fn observe_asr(&self, runtime: Arc<AsrWorkerRuntime>) {
        self.observe(runtime.supervised_core());
    }
    pub fn observe_vad(&self, runtime: Arc<VadWorkerRuntime>) {
        self.observe(runtime.supervised_core());
    }

    pub(in crate::workers) fn observe(&self, runtime: Arc<dyn Supervised>) {
        runtime.attach_supervisor(&self.waker);
        observe(&self.runtimes, &runtime);
        self.waker.wake();
    }
}

fn observe(runtimes: &Mutex<Vec<Weak<dyn Supervised>>>, runtime: &Arc<dyn Supervised>) {
    let mut runtimes = runtimes.lock().expect("worker supervisor poisoned");
    runtimes.retain(|entry| entry.strong_count() > 0);
    let weak = Arc::downgrade(runtime);
    if !runtimes.iter().any(|entry| entry.ptr_eq(&weak)) {
        runtimes.push(weak);
    }
}

fn live(runtimes: &Mutex<Vec<Weak<dyn Supervised>>>) -> Vec<Arc<dyn Supervised>> {
    let mut runtimes = runtimes.lock().expect("worker supervisor poisoned");
    let mut live = Vec::with_capacity(runtimes.len());
    runtimes.retain(|entry| match entry.upgrade() {
        Some(runtime) => {
            live.push(runtime);
            true
        }
        None => false,
    });
    live
}

impl Drop for WorkerSupervisor {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.waker.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
