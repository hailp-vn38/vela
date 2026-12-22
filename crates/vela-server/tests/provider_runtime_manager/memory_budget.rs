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
async fn m11_os_shortage_does_not_evict_remote_runtimes() {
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

/// Local runtimes, one per revision, that give `freed` bytes back to `probe` when unloaded.
struct LocalBuilder {
    probe: Arc<FixedMemoryProbe>,
    freed: u64,
}
struct LocalResource {
    probe: Arc<FixedMemoryProbe>,
    freed: u64,
}
impl RuntimeResource for LocalResource {
    fn unload(&self) -> bool {
        use vela_server::services::provider::runtime::MemoryProbe;
        let available = self.probe.available_bytes().unwrap();
        self.probe.set_available(Some(available + self.freed));
        true
    }
}
impl RuntimeMaterializer for LocalBuilder {
    fn plan(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        let revision = u8::try_from(snapshot.revision).unwrap();
        Ok(vela_server::services::provider_runtime::RuntimePlan {
            resource_key: Some(vela_server::services::provider_runtime::ResourceKey(
                [revision; 32],
            )),
            ..vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
                2,
            )
        })
    }
    fn build(
        &self,
        _: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        Ok(Arc::new(LocalResource {
            probe: self.probe.clone(),
            freed: self.freed,
        }))
    }
}

/// A manager with idle local revisions 1 and 2, then `available` bytes of free RAM.
async fn idle_local_manager(freed: u64, available: u64) -> Arc<ProviderRuntimeManager> {
    let probe = probe_with_available(Some(1 << 40));
    let builder = LocalBuilder {
        probe: probe.clone(),
        freed,
    };
    let manager = os_manager(Arc::new(builder), probe.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    drop(manager.acquire(snapshot(2)).await.unwrap());
    probe.set_available(Some(available));
    manager
}

#[tokio::test]
async fn m11_os_shortage_evicts_idle_local_runtime_above_floor() {
    let manager = idle_local_manager(10, PRESSURE_FLOOR_BYTES).await;
    drop(manager.acquire(snapshot(3)).await.unwrap());
    assert!(!ready(&manager, 1) && ready(&manager, 2) && ready(&manager, 3));
    assert_eq!(pressure_evictions(&manager), 1);
}

#[tokio::test]
async fn m11_os_shortage_stops_when_eviction_frees_nothing() {
    let manager = idle_local_manager(0, PRESSURE_FLOOR_BYTES).await;
    assert!(matches!(
        manager.acquire(snapshot(3)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    assert!(!ready(&manager, 1) && ready(&manager, 2));
}

#[tokio::test]
async fn m11_os_shortage_keeps_idle_runtimes_that_cannot_cover_it() {
    // 10 + floor is needed and 20 idle bytes exist, so 11 bytes below the floor is out of reach.
    let manager = idle_local_manager(10, PRESSURE_FLOOR_BYTES - 11).await;
    assert!(matches!(
        manager.acquire(snapshot(3)).await,
        Err(RuntimeError::MemoryPressure)
    ));
    assert!(ready(&manager, 1) && ready(&manager, 2));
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

/// Probe whose `available` follows a script, one entry per read; the last entry repeats.
struct ScriptedProbe(std::sync::Mutex<std::collections::VecDeque<Option<u64>>>);
impl ScriptedProbe {
    fn script(&self, reads: impl IntoIterator<Item = Option<u64>>) {
        *self.0.lock().unwrap() = reads.into_iter().collect();
    }
}
impl vela_server::services::provider::runtime::MemoryProbe for ScriptedProbe {
    fn limit_bytes(&self) -> Option<u64> {
        Some(1 << 50)
    }
    fn available_bytes(&self) -> Option<u64> {
        let mut script = self.0.lock().unwrap();
        if script.len() > 1 {
            script.pop_front().unwrap()
        } else {
            script[0]
        }
    }
    fn process_rss_bytes(&self) -> Option<u64> {
        None
    }
}

fn pressure_evictions(manager: &ProviderRuntimeManager) -> u64 {
    manager.metrics().snapshot()["counters"]["pressure_eviction"]
        .as_u64()
        .expect("pressure eviction counter")
}

fn ready(manager: &ProviderRuntimeManager, revision: i64) -> bool {
    manager.inspect(1, 1).ready_revisions.contains(&revision)
}

const LOW: u64 = PRESSURE_FLOOR_BYTES - 1;

#[tokio::test]
async fn m6_pressure_evicts_idle_runtime() {
    let probe = Arc::new(ScriptedProbe(std::sync::Mutex::new([Some(1 << 40)].into())));
    let manager = ProviderRuntimeManager::new(
        os_limits(),
        Arc::new(Builder(Arc::default())),
        AdmissionGate::open(),
        probe.clone(),
    )
    .unwrap();
    drop(manager.acquire(snapshot(1)).await.unwrap());
    drop(manager.acquire(snapshot(2)).await.unwrap());
    // Cycle start reads low, the re-read after the first drain has recovered.
    probe.script([Some(LOW), Some(2 * PRESSURE_FLOOR_BYTES)]);
    manager.relieve_memory_pressure().await;
    assert_eq!(pressure_evictions(&manager), 1);
    assert_eq!(evictions(&manager), 1);
    assert!(!ready(&manager, 1) && ready(&manager, 2));
    assert_eq!(manager.accounting().reserved_bytes, 10);
}

fn os_limits() -> RuntimeLimits {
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
    }
}

#[tokio::test]
async fn m6_pressure_stops_without_progress() {
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(Builder(Arc::default())), probe.clone());
    for revision in 1..=3 {
        drop(manager.acquire(snapshot(revision)).await.unwrap());
    }
    probe.set_available(Some(LOW));
    manager.relieve_memory_pressure().await;
    assert_eq!(pressure_evictions(&manager), 1);
    assert!(!ready(&manager, 1) && ready(&manager, 2) && ready(&manager, 3));
}

struct StuckResource;
impl RuntimeResource for StuckResource {
    fn unload(&self) -> bool {
        false
    }
}
struct StuckBuilder;
impl RuntimeMaterializer for StuckBuilder {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                vela_server::services::provider_runtime::MemoryProfile::configured(10),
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
        Ok(Arc::new(StuckResource))
    }
}

#[tokio::test]
async fn m6_pressure_drain_error_ends_cycle_and_next_cycle_runs() {
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(StuckBuilder), probe.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    drop(manager.acquire(snapshot(2)).await.unwrap());
    probe.set_available(Some(LOW));
    assert_eq!(manager.relieve_memory_pressure().await, 0);
    assert_eq!(pressure_evictions(&manager), 0);
    // Without an unload acknowledgement the reservation is kept (ADR 0071).
    assert_eq!(manager.accounting().reserved_bytes, 20);
    // The error ends the cycle only; a later cycle still runs and returns.
    assert_eq!(manager.relieve_memory_pressure().await, 0);
}

#[tokio::test]
async fn m6_pressure_skips_leased() {
    let health = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(HealthBuilder(health)), probe.clone());
    let leased = manager.acquire(snapshot(2)).await.unwrap();
    probe.set_available(Some(LOW));
    assert_eq!(manager.relieve_memory_pressure().await, 0);
    assert_eq!(pressure_evictions(&manager), 0);
    assert_eq!(manager.accounting().reserved_bytes, 10);
    drop(leased);
}

#[tokio::test]
async fn m1_unknown_available_does_not_evict() {
    let probe = probe_with_available(Some(1 << 40));
    let manager = os_manager(Arc::new(Builder(Arc::default())), probe.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    probe.set_available(None);
    assert_eq!(manager.relieve_memory_pressure().await, 0);
    assert!(ready(&manager, 1));
}

#[tokio::test]
async fn pressure_task_does_not_keep_manager_alive() {
    let manager = os_manager(
        Arc::new(Builder(Arc::default())),
        probe_with_available(None),
    );
    let weak = Arc::downgrade(&manager);
    drop(manager);
    assert!(weak.upgrade().is_none());
}
