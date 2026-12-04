use std::sync::{Arc, atomic::AtomicUsize, atomic::Ordering};

use super::harness::*;
use vela_server::services::provider::runtime::{FixedMemoryProbe, PRESSURE_FLOOR_BYTES};

const GIB: u64 = 1024 * 1024 * 1024;

fn manager_with(
    count: Arc<AtomicUsize>,
    configured: Option<u64>,
    probe: FixedMemoryProbe,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 4,
            max_waiters: 16,
            max_resident_bytes: configured,
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 1000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 1000,
        },
        Arc::new(Builder(count)),
        AdmissionGate::open(),
        Arc::new(probe),
    )
    .unwrap()
}

fn budget(configured: Option<u64>, probe: FixedMemoryProbe) -> u64 {
    manager_with(Arc::default(), configured, probe)
        .accounting()
        .budget_bytes
}

#[tokio::test]
async fn budget_follows_probe_and_config() {
    let ten = || FixedMemoryProbe::new(Some(10 * GIB), Some(10 * GIB), None);
    assert_eq!(budget(Some(4 * GIB), ten()), 4 * GIB);
    assert_eq!(budget(None, ten()), 6 * GIB);
    assert_eq!(budget(Some(1234), FixedMemoryProbe::unknown()), 1234);
    assert_eq!(budget(None, FixedMemoryProbe::unknown()), 8 * GIB);
}

#[tokio::test]
async fn m10_estimate_above_budget_is_configuration() {
    let count = Arc::new(AtomicUsize::new(0));
    // Builder estimates 10 bytes; the budget is 5.
    let manager = manager_with(count.clone(), Some(5), FixedMemoryProbe::large());
    assert!(matches!(
        manager.acquire(snapshot(1)).await,
        Err(RuntimeError::Configuration)
    ));
    assert_eq!(manager.accounting().reserved_bytes, 0);
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn estimate_within_budget_still_builds() {
    let count = Arc::new(AtomicUsize::new(0));
    let manager = manager_with(count.clone(), Some(10), FixedMemoryProbe::large());
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 10);
    drop(lease);
}

fn os_manager(
    builder: Arc<dyn RuntimeMaterializer>,
    probe: Arc<FixedMemoryProbe>,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 4,
            max_waiters: 16,
            max_resident_bytes: Some(1000),
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 1000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 60_000,
        },
        builder,
        AdmissionGate::open(),
        probe,
    )
    .unwrap()
}

fn probe_with_available(available: Option<u64>) -> Arc<FixedMemoryProbe> {
    Arc::new(FixedMemoryProbe::new(Some(1 << 50), available, None))
}

fn evictions(manager: &ProviderRuntimeManager) -> u64 {
    manager.metrics().snapshot()["counters"]["eviction"]
        .as_u64()
        .expect("eviction counter")
}

#[tokio::test]
async fn m2_admission_refuses_when_os_memory_is_short() {
    let count = Arc::new(AtomicUsize::new(0));
    // Builder needs 10 bytes; one byte less than bytes + floor is available.
    let probe = probe_with_available(Some(10 + PRESSURE_FLOOR_BYTES - 1));
    let manager = os_manager(Arc::new(Builder(count.clone())), probe);
    assert!(matches!(
        manager.acquire(snapshot(1)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert_eq!(manager.accounting().reserved_bytes, 0);
}

#[tokio::test]
async fn m2_pending_builds_count_against_available() {
    let (entered_tx, mut entered_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(
        Arc::new(GatedBuilder {
            entered: entered_tx,
            release: std::sync::Mutex::new(release_rx),
        }),
        probe.clone(),
    );
    let first = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.acquire(snapshot(1)).await })
    };
    entered_rx.recv().await.unwrap();
    // One build holds 10 bytes and the next needs 10: one byte short of both plus floor.
    probe.set_available(Some(10 + 10 + PRESSURE_FLOOR_BYTES - 1));
    assert!(matches!(
        manager.acquire(snapshot(2)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    probe.set_available(Some(10 + 10 + PRESSURE_FLOOR_BYTES));
    let second = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.acquire(snapshot(2)).await })
    };
    release_tx.send(()).unwrap();
    entered_rx.recv().await.unwrap();
    release_tx.send(()).unwrap();
    drop(first.await.unwrap().unwrap());
    drop(second.await.unwrap().unwrap());
}

#[tokio::test]
async fn m2_shared_alias_ignores_os_memory() {
    let count = Arc::new(AtomicUsize::new(0));
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(SharedBuilder(count.clone())), probe.clone());
    let owner = manager.acquire(snapshot(1)).await.unwrap();
    probe.set_available(Some(0));
    let alias = manager.acquire(snapshot(2)).await.unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    drop((owner, alias));
}

#[tokio::test]
async fn m11_os_shortage_does_not_evict() {
    let count = Arc::new(AtomicUsize::new(0));
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(Builder(count.clone())), probe.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    probe.set_available(Some(PRESSURE_FLOOR_BYTES));
    assert!(matches!(
        manager.acquire(snapshot(2)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    assert!(manager.inspect(1, 1).ready_revisions.contains(&1));
    assert_eq!(evictions(&manager), 0);
}

#[tokio::test]
async fn m1_unknown_available_skips_os_check() {
    let count = Arc::new(AtomicUsize::new(0));
    let manager = os_manager(Arc::new(Builder(count)), probe_with_available(None));
    drop(manager.acquire(snapshot(1)).await.unwrap());
}

#[tokio::test]
async fn probe_is_read_on_every_acquire() {
    let count = Arc::new(AtomicUsize::new(0));
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(Builder(count)), probe.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    probe.set_available(Some(0));
    assert!(matches!(
        manager.acquire(snapshot(2)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    assert_eq!(manager.accounting().available_bytes, Some(0));
    probe.set_available(Some(1 << 40));
    drop(manager.acquire(snapshot(2)).await.unwrap());
}
