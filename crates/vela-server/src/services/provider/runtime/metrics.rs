//! Fixed-cardinality aggregate metrics. No provider IDs, revisions or resource hashes are labels.
use crate::telemetry::duration::{DURATION_BOUNDS_MS, DurationHistogram, DurationTimer};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
pub enum RuntimePhase {
    Queue,
    Build,
    Acquisition,
    Unload,
    WorkerInit,
    Warmup,
    /// Ensuring the provider's declared assets are present on disk.
    ArtifactPrepare,
    /// Adapter-owned native construction, e.g. reading the pinned ZeroTTS contract.
    ProviderContract,
    /// Wall time of one complete native materialization, from preparation through retention.
    RuntimeTotal,
}
const PHASES: [&str; RuntimePhase::RuntimeTotal as usize + 1] = [
    "queue",
    "build",
    "acquisition",
    "unload",
    "worker_init",
    "warmup",
    "artifact_prepare",
    "provider_contract",
    "runtime_total",
];

#[derive(Clone, Copy)]
pub enum RuntimeCounter {
    Hit,
    Miss,
    Coalesced,
    BuildSuccess,
    BuildFailure,
    Eviction,
    PressureEviction,
    ObsoleteIntent,
    DroppedIntent,
    Reload,
    EstimateExceeded,
}
const COUNTERS: [&str; RuntimeCounter::EstimateExceeded as usize + 1] = [
    "hit",
    "miss",
    "coalesced",
    "build_success",
    "build_failure",
    "eviction",
    "pressure_eviction",
    "obsolete_intent",
    "dropped_intent",
    "reload",
    "estimate_exceeded",
];

#[derive(Default)]
pub struct RuntimeMetrics {
    counters: [AtomicU64; COUNTERS.len()],
    durations: [DurationHistogram; PHASES.len()],
}
impl RuntimeMetrics {
    pub fn increment(&self, counter: RuntimeCounter) {
        self.counters[counter as usize].fetch_add(1, Ordering::Relaxed);
    }
    pub fn observe(&self, phase: RuntimePhase, elapsed: std::time::Duration) {
        self.durations[phase as usize].observe(elapsed);
    }
    pub fn timer(&self, phase: RuntimePhase) -> DurationTimer {
        self.durations[phase as usize].timer()
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let counters: serde_json::Map<_, _> = COUNTERS
            .into_iter()
            .zip(&self.counters)
            .map(|(name, count)| (name.into(), count.load(Ordering::Relaxed).into()))
            .collect();
        let phases: serde_json::Map<_, _> = PHASES
            .into_iter()
            .zip(&self.durations)
            .map(|(name, histogram)| (name.into(), histogram.snapshot()))
            .collect();
        serde_json::json!({
            "counters": counters,
            "duration_ms": {"upper_bounds": DURATION_BOUNDS_MS, "phases": phases},
        })
    }
}
