use std::sync::{Arc, atomic::AtomicUsize, atomic::Ordering};

use super::harness::*;
use vela_server::services::provider::runtime::FixedMemoryProbe;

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
