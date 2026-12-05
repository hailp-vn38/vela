use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Persisting a learned estimate failed. The cause is logged where it happened; callers only
/// need to know the value was not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreError;

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("provider runtime estimate store failed")
    }
}

impl std::error::Error for StoreError {}

/// Where learned resident-memory estimates live between process runs.
///
/// Implementations keep the larger of the stored and the recorded value, so an estimate only grows.
pub trait EstimateStore: Send + Sync {
    /// Every stored `(fingerprint, peak_bytes)`. The manager reads this once when it is created.
    fn load_all(&self) -> Vec<(String, u64)>;
    /// Called from the provider-load thread after a build, never under the registry lock.
    fn record(&self, fingerprint: &str, adapter: &str, peak_bytes: u64) -> Result<(), StoreError>;
}

/// Process-local store, used without a database and in tests.
#[derive(Default)]
pub struct MemoryEstimateStore {
    peaks: Mutex<HashMap<String, u64>>,
    records: AtomicUsize,
}

impl MemoryEstimateStore {
    /// How many times `record` was called.
    pub fn records(&self) -> usize {
        self.records.load(Ordering::SeqCst)
    }
}

impl EstimateStore for MemoryEstimateStore {
    fn load_all(&self) -> Vec<(String, u64)> {
        let mut all: Vec<_> = self
            .peaks
            .lock()
            .expect("estimate store poisoned")
            .iter()
            .map(|(fingerprint, bytes)| (fingerprint.clone(), *bytes))
            .collect();
        all.sort();
        all
    }

    fn record(&self, fingerprint: &str, _: &str, peak_bytes: u64) -> Result<(), StoreError> {
        let mut peaks = self.peaks.lock().expect("estimate store poisoned");
        let peak = peaks.entry(fingerprint.to_string()).or_default();
        *peak = (*peak).max(peak_bytes);
        self.records.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
