//! Unload must not stall the registry, and a quarantined resource nobody uses must be replaced
//! without waiting out its idle lifetime.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
use std::time::Duration;

use super::harness::*;
use vela_server::services::provider_runtime::{FixedMemoryProbe, MemoryProfile, RuntimeState};

type Build = Box<dyn Fn(usize) -> Arc<dyn RuntimeResource> + Send + Sync>;

/// Hands out whatever `build` returns for the n-th attempt.
struct ScriptedBuilder {
    attempts: AtomicUsize,
    build: Build,
}
impl RuntimeMaterializer for ScriptedBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                MemoryProfile::configured(10),
                2,
            ),
        )
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok((self.build)(self.attempts.fetch_add(1, Ordering::SeqCst)))
    }
}

/// The idle lifetime is far longer than any test, so only recovery can unload a resource.
fn manager_building(build: Build) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_resident_bytes: Some(40),
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 2000,
            idle_ttl_ms: 600_000,
            ..RuntimeLimits::default()
        },
        Arc::new(ScriptedBuilder {
            attempts: AtomicUsize::new(0),
            build,
        }),
        AdmissionGate::open(),
        Arc::new(FixedMemoryProbe::large()),
    )
    .unwrap()
}

/// Like the production resource: `unload` keeps the lock `unload_ready` needs until it returns.
struct SlowUnload {
    native: Mutex<()>,
    entered: tokio::sync::mpsc::UnboundedSender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}
impl RuntimeResource for SlowUnload {
    fn unload_ready(&self) -> bool {
        let _native = self.native.lock().unwrap();
        true
    }
    fn unload(&self) -> bool {
        let _native = self.native.lock().unwrap();
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().is_ok()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn running_unload_does_not_block_the_registry() {
    let (entered, mut entered_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release, release_rx) = mpsc::channel();
    let resource = Arc::new(SlowUnload {
        native: Mutex::new(()),
        entered,
        release: Mutex::new(release_rx),
    });
    let manager = manager_building(Box::new(move |_| resource.clone()));
    drop(manager.acquire(snapshot(1)).await.unwrap());
    let unload = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.evict_idle().await })
    };
    entered_rx.recv().await.unwrap();

    let (done, done_rx) = mpsc::channel();
    let second = {
        let manager = manager.clone();
        tokio::spawn(async move {
            let drained = manager.evict_idle().await;
            done.send((drained, manager.state(&ProviderVersion::database(1, 1))))
                .unwrap();
        })
    };
    let observed =
        tokio::task::spawn_blocking(move || done_rx.recv_timeout(Duration::from_secs(1)))
            .await
            .unwrap();
    release.send(()).unwrap();
    assert_eq!(unload.await.unwrap().unwrap(), 1);
    second.await.unwrap();
    assert_eq!(
        observed.expect("a second drain waited for the running unload"),
        (Ok(0), RuntimeState::Draining)
    );
}

struct Flagged {
    healthy: Arc<AtomicBool>,
    /// Unloads that still answer "not finished", as a worker thread that has yet to exit does.
    pending_unloads: AtomicUsize,
}
impl RuntimeResource for Flagged {
    fn health_flags(&self) -> Vec<Arc<AtomicBool>> {
        vec![self.healthy.clone()]
    }
    fn unload(&self) -> bool {
        self.pending_unloads
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_err()
    }
}

/// The first resource is controlled by the returned flag; every later one is healthy.
fn flagged_manager(pending_unloads: usize) -> (Arc<ProviderRuntimeManager>, Arc<AtomicBool>) {
    let first = Arc::new(AtomicBool::new(true));
    let healthy = first.clone();
    let manager = manager_building(Box::new(move |attempt| {
        Arc::new(Flagged {
            healthy: if attempt == 0 {
                healthy.clone()
            } else {
                Arc::new(AtomicBool::new(true))
            },
            pending_unloads: AtomicUsize::new(if attempt == 0 { pending_unloads } else { 0 }),
        })
    }));
    (manager, first)
}

#[tokio::test]
async fn unused_unhealthy_runtime_is_rebuilt_by_the_next_acquire() {
    let (manager, health) = flagged_manager(0);
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    health.store(false, Ordering::Release);
    // A session still uses it: nothing may unload it, so the version stays refused.
    assert!(matches!(
        manager.acquire(snapshot(1)).await,
        Err(RuntimeError::Quarantined)
    ));
    drop(lease);

    let replacement = manager.acquire(snapshot(1)).await.unwrap();
    assert_eq!(manager.accounting().build_attempts, 2);
    assert_eq!(manager.accounting().reserved_bytes, 10);
    drop(replacement);
}

#[tokio::test]
async fn expiry_sweep_unloads_a_quarantined_runtime_before_its_idle_lifetime() {
    let (manager, health) = flagged_manager(0);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert_eq!(manager.evict_expired().await.unwrap(), 0);
    health.store(false, Ordering::Release);
    assert_eq!(manager.evict_expired().await.unwrap(), 1);
    assert_eq!(manager.accounting().reserved_bytes, 0);
}

#[tokio::test]
async fn runtime_whose_first_unload_was_not_finished_recovers_on_the_next_acquire() {
    let (manager, _health) = flagged_manager(1);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert_eq!(manager.evict_idle().await, Err(RuntimeError::Quarantined));
    assert_eq!(
        manager.state(&ProviderVersion::database(1, 1)),
        RuntimeState::Quarantined
    );
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert_eq!(manager.accounting().build_attempts, 2);
}
