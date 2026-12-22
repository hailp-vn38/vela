use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use super::harness::*;
use vela_server::{
    config::DatabaseConfig,
    database::{Database, provider_runtime_estimates::DatabaseEstimateStore},
    services::provider::runtime::{
        EstimateStore, FixedMemoryProbe, MemoryEstimateStore, MemoryProbe, MemoryProfile,
        StoreError,
    },
};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// Grows the fixed probe's RSS by `grow` while it builds, standing in for a real model load.
struct MeasuredBuilder {
    probe: Arc<FixedMemoryProbe>,
    grow: AtomicU64,
    configured: Option<u64>,
    default_bytes: u64,
    fingerprinted: bool,
    fail: Option<RuntimeError>,
    entered: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl MeasuredBuilder {
    fn new(probe: Arc<FixedMemoryProbe>, grow: u64) -> Self {
        Self {
            probe,
            grow: AtomicU64::new(grow),
            configured: None,
            default_bytes: 10,
            fingerprinted: true,
            fail: None,
            entered: None,
            release: Mutex::new(None),
        }
    }
}

impl RuntimeMaterializer for MeasuredBuilder {
    fn plan(
        &self,
        snapshot: &DesiredProvider,
    ) -> Result<vela_server::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(
            vela_server::services::provider_runtime::RuntimePlan::isolated(
                MemoryProfile {
                    configured_bytes: self.configured,
                    fingerprint: self
                        .fingerprinted
                        .then(|| format!("fp-{}", snapshot.adapter)),
                    default_bytes: self.default_bytes,
                },
                2,
            ),
        )
    }
    fn build(
        &self,
        snapshot: &DesiredProvider,
        _: Option<PreparedRuntime>,
        _: vela_server::workers::ProviderRuntimeAdmission,
        _: Option<&dyn vela_server::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        if let Some(entered) = &self.entered {
            entered.send(snapshot.adapter.clone()).unwrap();
        }
        if let Some(release) = self.release.lock().unwrap().as_ref() {
            release.recv().unwrap();
        }
        if let Some(base) = self.probe.process_rss_bytes() {
            self.probe
                .set_rss(Some(base + self.grow.load(Ordering::SeqCst)));
        }
        match self.fail {
            Some(error) => Err(error),
            None => Ok(Arc::new(Resource)),
        }
    }
}

fn probe() -> Arc<FixedMemoryProbe> {
    Arc::new(FixedMemoryProbe::new(
        Some(1 << 50),
        Some(1 << 50),
        Some(GIB),
    ))
}

fn manager_with(
    builder: Arc<dyn RuntimeMaterializer>,
    probe: Arc<FixedMemoryProbe>,
    store: Arc<dyn EstimateStore>,
    max_parallel_loads: usize,
    budget: u64,
) -> Arc<ProviderRuntimeManager> {
    ProviderRuntimeManager::with_estimate_store(
        RuntimeLimits {
            max_parallel_loads,
            max_pending_loads: 4,
            max_waiters: 16,
            max_resident_bytes: Some(budget),
            max_resources: 4,
            max_version_entries: 8,
            admission_timeout_ms: 5000,
            failure_cooldown_ms: 100,
            idle_ttl_ms: 60_000,
        },
        builder,
        AdmissionGate::open(),
        probe,
        store,
        vela_server::session::PilotAdmission::new(false),
    )
    .unwrap()
}

fn simple(
    grow: u64,
    store: Arc<dyn EstimateStore>,
) -> (Arc<ProviderRuntimeManager>, Arc<MeasuredBuilder>) {
    let probe = probe();
    let builder = Arc::new(MeasuredBuilder::new(probe.clone(), grow));
    (
        manager_with(builder.clone(), probe, store, 1, 10 * GIB),
        builder,
    )
}

fn other(id: i64, adapter: &str) -> DesiredProvider {
    DesiredProvider {
        id,
        adapter: adapter.into(),
        ..snapshot(1)
    }
}

fn learned(store: &MemoryEstimateStore, fingerprint: &str) -> Option<u64> {
    store
        .load_all()
        .into_iter()
        .find(|(key, _)| key == fingerprint)
        .map(|(_, bytes)| bytes)
}

/// Learning runs on the build thread after the waiter is woken, so observers poll for it.
async fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..200 {
        if condition() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn learned_is(store: &MemoryEstimateStore, fingerprint: &str, bytes: u64) {
    eventually("learned value", || {
        learned(store, fingerprint) == Some(bytes)
    })
    .await;
}

async fn settled(manager: &ProviderRuntimeManager, count: usize) {
    eventually("learned estimate", || {
        manager.accounting().learned_estimates == count
    })
    .await;
}

fn exceeded(manager: &ProviderRuntimeManager) -> u64 {
    manager.metrics().snapshot()["counters"]["estimate_exceeded"]
        .as_u64()
        .expect("estimate_exceeded counter")
}

#[tokio::test]
async fn m3_learned_estimate_only_grows() {
    let store = Arc::new(MemoryEstimateStore::default());
    let (manager, builder) = simple(100 * MIB, store.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    learned_is(&store, "fp-openai", 130 * MIB).await;
    builder.grow.store(50 * MIB, Ordering::SeqCst);
    drop(manager.acquire(snapshot(2)).await.unwrap());
    eventually("second record", || store.records() == 2).await;
    assert_eq!(learned(&store, "fp-openai"), Some(130 * MIB));
    builder.grow.store(200 * MIB, Ordering::SeqCst);
    drop(manager.acquire(snapshot(3)).await.unwrap());
    learned_is(&store, "fp-openai", 260 * MIB).await;
    assert_eq!(manager.accounting().learned_estimates, 1);
}

#[tokio::test]
async fn learned_value_drives_next_admission_of_same_fingerprint_only() {
    let store = Arc::new(MemoryEstimateStore::default());
    let (manager, _) = simple(100 * MIB, store);
    let first = manager.acquire(snapshot(1)).await.unwrap();
    settled(&manager, 1).await;
    assert_eq!(manager.accounting().reserved_bytes, 10);
    let second = manager.acquire(snapshot(2)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 10 + 130 * MIB);
    let third = manager.acquire(other(2, "elsewhere")).await.unwrap();
    // A different fingerprint has nothing learned, so it reserves its default.
    assert_eq!(manager.accounting().reserved_bytes, 20 + 130 * MIB);
    drop((first, second, third));
}

#[tokio::test]
async fn m4_reservation_unchanged_after_learning() {
    let store = Arc::new(MemoryEstimateStore::default());
    let (manager, _) = simple(100 * MIB, store);
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    settled(&manager, 1).await;
    assert_eq!(manager.accounting().reserved_bytes, 10);
    drop(lease);
    assert_eq!(manager.accounting().reserved_bytes, 10);
}

struct FailingStore;
impl EstimateStore for FailingStore {
    fn load_all(&self) -> Vec<(String, u64)> {
        Vec::new()
    }
    fn record(&self, _: &str, _: &str, _: u64) -> Result<(), StoreError> {
        Err(StoreError)
    }
}

#[tokio::test]
async fn m5_store_failure_does_not_fail_build() {
    let (manager, _) = simple(100 * MIB, Arc::new(FailingStore));
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    assert!(manager.inspect(1, 1).ready_revisions.contains(&1));
    drop(lease);
}

#[tokio::test]
async fn m7_configured_estimate_beats_learned() {
    let store = Arc::new(MemoryEstimateStore::default());
    let probe = probe();
    let mut builder = MeasuredBuilder::new(probe.clone(), 100 * MIB);
    builder.configured = Some(10);
    let manager = manager_with(Arc::new(builder), probe, store.clone(), 1, 10 * GIB);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    learned_is(&store, "fp-openai", 130 * MIB).await;
    let second = manager.acquire(snapshot(2)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 20);
    drop(second);
}

#[tokio::test]
async fn m9_remote_build_is_not_measured() {
    let store = Arc::new(MemoryEstimateStore::default());
    let probe = probe();
    let mut builder = MeasuredBuilder::new(probe.clone(), 100 * MIB);
    builder.fingerprinted = false;
    let manager = manager_with(Arc::new(builder), probe, store.clone(), 1, 10 * GIB);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert!(store.load_all().is_empty());
    assert_eq!(manager.accounting().learned_estimates, 0);
}

#[tokio::test]
async fn failed_or_quarantined_build_does_not_learn() {
    for error in [RuntimeError::Unavailable, RuntimeError::Quarantined] {
        let store = Arc::new(MemoryEstimateStore::default());
        let probe = probe();
        let mut builder = MeasuredBuilder::new(probe.clone(), 100 * MIB);
        builder.fail = Some(error);
        let manager = manager_with(Arc::new(builder), probe, store.clone(), 1, 10 * GIB);
        assert!(manager.acquire(snapshot(1)).await.is_err());
        assert!(store.load_all().is_empty());
    }
}

#[tokio::test]
async fn nothing_is_learned_when_rss_did_not_grow() {
    let store = Arc::new(MemoryEstimateStore::default());
    let (manager, _) = simple(0, store.clone());
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert!(store.load_all().is_empty());
}

#[tokio::test]
async fn nothing_is_learned_when_rss_is_unreadable() {
    let store = Arc::new(MemoryEstimateStore::default());
    let probe = Arc::new(FixedMemoryProbe::new(Some(1 << 50), Some(1 << 50), None));
    let builder = Arc::new(MeasuredBuilder::new(probe.clone(), 100 * MIB));
    let manager = manager_with(builder, probe, store.clone(), 1, 10 * GIB);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    assert!(store.load_all().is_empty());
}

#[tokio::test]
async fn estimate_exceeded_compares_raw_measurement_to_reservation() {
    // Reserved 100 MiB. 80 MiB measured fits raw even though 80 * 1.3 = 104 does not.
    let store = Arc::new(MemoryEstimateStore::default());
    let probe = probe();
    let mut builder = MeasuredBuilder::new(probe.clone(), 80 * MIB);
    builder.default_bytes = 100 * MIB;
    let builder = Arc::new(builder);
    let manager = manager_with(builder.clone(), probe, store, 1, 10 * GIB);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    settled(&manager, 1).await;
    assert_eq!(exceeded(&manager), 0);
    // A different fingerprint, so the reservation is again the 100 MiB default.
    builder.grow.store(120 * MIB, Ordering::SeqCst);
    drop(manager.acquire(other(2, "elsewhere")).await.unwrap());
    eventually("exceeded estimate", || exceeded(&manager) == 1).await;
}

#[tokio::test]
async fn learned_estimate_keeps_a_quarter_of_the_default() {
    let store = Arc::new(MemoryEstimateStore::default());
    let probe = probe();
    // The build measures almost nothing, as when the allocator reuses freed pages.
    let mut builder = MeasuredBuilder::new(probe.clone(), MIB);
    builder.default_bytes = 400 * MIB;
    let manager = manager_with(Arc::new(builder), probe, store.clone(), 1, 10 * GIB);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    learned_is(&store, "fp-openai", 2 * MIB).await;
    manager.evict_idle().await.unwrap();
    let lease = manager.acquire(snapshot(2)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 100 * MIB);
    drop(lease);
}

#[tokio::test]
async fn m10_learned_estimate_clamped_to_budget() {
    let store = Arc::new(MemoryEstimateStore::default());
    store.record("fp-openai", "openai", 130 * MIB).unwrap();
    let probe = probe();
    let builder = Arc::new(MeasuredBuilder::new(probe.clone(), 0));
    let manager = manager_with(builder, probe, store.clone(), 1, 1000);
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 1000);
    assert_eq!(learned(&store, "fp-openai"), Some(130 * MIB));
    drop(lease);
}

#[tokio::test]
async fn m8_unlearned_build_runs_alone() {
    let (entered_tx, mut entered_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let probe = probe();
    let mut builder = MeasuredBuilder::new(probe.clone(), MIB);
    builder.entered = Some(entered_tx);
    *builder.release.lock().unwrap() = Some(release_rx);
    let manager = manager_with(
        Arc::new(builder),
        probe,
        Arc::new(MemoryEstimateStore::default()),
        2,
        10 * GIB,
    );
    let first = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.acquire(other(1, "first")).await })
    };
    assert_eq!(entered_rx.recv().await.unwrap(), "first");
    let second = {
        let manager = manager.clone();
        tokio::spawn(async move { manager.acquire(other(3, "second")).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(entered_rx.try_recv().is_err(), "second build started early");
    release_tx.send(()).unwrap();
    assert_eq!(entered_rx.recv().await.unwrap(), "second");
    release_tx.send(()).unwrap();
    drop(first.await.unwrap().unwrap());
    drop(second.await.unwrap().unwrap());
}

async fn open_database() -> (Database, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("runtime-estimates-{}.db", uuid::Uuid::new_v4()));
    let database = Database::connect(&DatabaseConfig {
        url: format!("sqlite://{}", path.display()),
        max_connections: 2,
        busy_timeout_ms: 5_000,
        migrate_on_start: true,
        devices: Default::default(),
        history: Default::default(),
    })
    .await
    .expect("open test database");
    (database, path)
}

#[tokio::test]
async fn learned_value_survives_restart_through_database() {
    let (database, path) = open_database().await;
    let store = Arc::new(DatabaseEstimateStore::load(database.clone()).await);
    let (manager, _) = simple(100 * MIB, store);
    drop(manager.acquire(snapshot(1)).await.unwrap());
    settled(&manager, 1).await;
    let mut stored = Vec::new();
    for _ in 0..200 {
        stored = DatabaseEstimateStore::load(database.clone())
            .await
            .load_all();
        if !stored.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(stored.len(), 1);
    drop(manager);

    let store = Arc::new(DatabaseEstimateStore::load(database.clone()).await);
    assert_eq!(store.load_all(), vec![("fp-openai".to_string(), 130 * MIB)]);
    let (manager, _) = simple(0, store.clone());
    assert_eq!(manager.accounting().learned_estimates, 1);
    let lease = manager.acquire(snapshot(1)).await.unwrap();
    assert_eq!(manager.accounting().reserved_bytes, 130 * MIB);
    drop(lease);

    // Only growth is stored.
    tokio::task::spawn_blocking({
        let store = store.clone();
        move || store.record("fp-openai", "openai", 5 * MIB).unwrap()
    })
    .await
    .unwrap();
    let reloaded = DatabaseEstimateStore::load(database).await;
    assert_eq!(
        reloaded.load_all(),
        vec![("fp-openai".to_string(), 130 * MIB)]
    );
    let _ = std::fs::remove_file(path);
}
