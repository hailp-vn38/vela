//! Fixed-cardinality aggregate metrics. No provider IDs, revisions or resource hashes are labels.
use serde::Serialize;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
#[derive(Clone, Copy)]
pub enum RuntimePhase {
    Snapshot,
    Queue,
    Build,
    Acquisition,
    WsAdmission,
    SwitchPrepare,
    SwitchCommit,
    Unload,
    WorkerInit,
    Warmup,
    /// Ensuring the provider's declared assets, including any missing download or transform.
    ArtifactPrepare,
    /// Resolving the provider's declared asset paths on the materialization path.
    ArtifactVerify,
    /// Adapter-owned native construction, e.g. reading the pinned ZeroTTS contract.
    ProviderContract,
    /// Wall time of one complete native materialization, from preparation through retention.
    RuntimeTotal,
    WsRouting,
    WsRuntime,
    WsExternalMcp,
    WsSpeaker,
    WsPreUpgrade,
    WsHelloWait,
    WsHelloInit,
    WsHelloSend,
    /// Handler entry to successful ServerHello send; excludes TCP/TLS and client receipt.
    WsConnect,
}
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
    SwitchFailure,
    EstimateExceeded,
}
/// Voice workload that can wait on Provider Capacity; a fixed metric and log label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAdmissionWorkload {
    Llm,
    Tts,
}
impl VoiceAdmissionWorkload {
    const ALL: [Self; 2] = [Self::Llm, Self::Tts];
    pub fn label(self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::Tts => "tts",
        }
    }
    /// Log subsystem of the Voice Session seam that owns this workload.
    pub fn subsystem(self) -> &'static str {
        match self {
            Self::Llm => "voice.llm",
            Self::Tts => "voice.tts",
        }
    }
}
/// Terminal outcome of an Admission Wait; `Refused` is a Capacity Refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAdmissionOutcome {
    Granted,
    Refused,
}
impl VoiceAdmissionOutcome {
    const ALL: [Self; 2] = [Self::Granted, Self::Refused];
    pub fn label(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Refused => "refused",
        }
    }
}
/// Admission telemetry a Voice Session seam reports; it never crosses the session protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAdmissionEvent {
    Waiting,
    Finished {
        outcome: VoiceAdmissionOutcome,
        waited_ms: u64,
    },
}
const BOUNDS: [u64; 15] = [
    1, 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 30000, 60000, 120000,
];
#[derive(Default, Serialize, Clone)]
struct DurationSummary {
    count: u64,
    sum_ms: u64,
    buckets: [u64; BOUNDS.len() + 1],
}
impl DurationSummary {
    fn record(&mut self, ms: u64) {
        let bucket = BOUNDS
            .iter()
            .position(|bound| ms <= *bound)
            .unwrap_or(BOUNDS.len());
        self.count = self.count.saturating_add(1);
        self.sum_ms = self.sum_ms.saturating_add(ms);
        self.buckets[bucket] = self.buckets[bucket].saturating_add(1);
    }
}
pub struct RuntimeMetrics {
    counters: [AtomicU64; 12],
    durations: [Mutex<DurationSummary>; RuntimePhase::WsConnect as usize + 1],
    voice_admission_waits: [[Mutex<DurationSummary>; VoiceAdmissionOutcome::ALL.len()];
        VoiceAdmissionWorkload::ALL.len()],
}
impl Default for RuntimeMetrics {
    fn default() -> Self {
        Self {
            counters: std::array::from_fn(|_| AtomicU64::new(0)),
            durations: std::array::from_fn(|_| Mutex::new(DurationSummary::default())),
            voice_admission_waits: std::array::from_fn(|_| {
                std::array::from_fn(|_| Mutex::new(DurationSummary::default()))
            }),
        }
    }
}
impl RuntimeMetrics {
    pub fn increment(&self, counter: RuntimeCounter) {
        self.counters[counter as usize].fetch_add(1, Ordering::Relaxed);
    }
    pub fn observe(&self, phase: RuntimePhase, elapsed: std::time::Duration) {
        self.durations[phase as usize]
            .lock()
            .expect("runtime metrics poisoned")
            .record(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX));
    }
    pub fn observe_voice_admission_wait(
        &self,
        workload: VoiceAdmissionWorkload,
        outcome: VoiceAdmissionOutcome,
        waited_ms: u64,
    ) {
        self.voice_admission_waits[workload as usize][outcome as usize]
            .lock()
            .expect("runtime metrics poisoned")
            .record(waited_ms);
    }
    pub fn timer(self: &Arc<Self>, phase: RuntimePhase) -> RuntimeTimer {
        RuntimeTimer {
            metrics: self.clone(),
            phase,
            started: Instant::now(),
        }
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let names = [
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
            "switch_failure",
            "estimate_exceeded",
        ];
        let phases = [
            "snapshot",
            "queue",
            "build",
            "acquisition",
            "ws_admission",
            "switch_prepare",
            "switch_commit",
            "unload",
            "worker_init",
            "warmup",
            "artifact_prepare",
            "artifact_verify",
            "provider_contract",
            "runtime_total",
            "ws_routing",
            "ws_runtime",
            "ws_external_mcp",
            "ws_speaker",
            "ws_pre_upgrade",
            "ws_hello_wait",
            "ws_hello_init",
            "ws_hello_send",
            "ws_connect",
        ];
        let counters: serde_json::Map<_, _> = names
            .into_iter()
            .zip(&self.counters)
            .map(|(name, count)| {
                (
                    name.into(),
                    serde_json::json!(count.load(Ordering::Relaxed)),
                )
            })
            .collect();
        let durations: serde_json::Map<_, _> = phases
            .into_iter()
            .zip(&self.durations)
            .map(|(name, summary)| {
                (
                    name.into(),
                    serde_json::to_value(summary.lock().expect("runtime metrics poisoned").clone())
                        .expect("safe metric serialization"),
                )
            })
            .collect();
        let voice_admission_waits = VoiceAdmissionWorkload::ALL
            .into_iter()
            .map(|workload| {
                let outcomes = VoiceAdmissionOutcome::ALL
                    .into_iter()
                    .map(|outcome| {
                        let summary = self.voice_admission_waits[workload as usize]
                            [outcome as usize]
                            .lock()
                            .expect("runtime metrics poisoned")
                            .clone();
                        (
                            outcome.label().into(),
                            serde_json::to_value(summary).expect("safe metric serialization"),
                        )
                    })
                    .collect::<serde_json::Map<_, _>>();
                (workload.label().into(), serde_json::Value::Object(outcomes))
            })
            .collect::<serde_json::Map<_, _>>();
        serde_json::json!({
            "counters":counters,
            "duration_ms":{"upper_bounds":BOUNDS,"phases":durations},
            "voice_admission_wait_ms":{"upper_bounds":BOUNDS,"workloads":voice_admission_waits}
        })
    }
}

pub struct RuntimeTimer {
    metrics: Arc<RuntimeMetrics>,
    phase: RuntimePhase,
    started: Instant,
}
impl Drop for RuntimeTimer {
    fn drop(&mut self) {
        self.metrics.observe(self.phase, self.started.elapsed());
    }
}

#[cfg(test)]
mod voice_admission_tests {
    use super::*;

    #[test]
    fn snapshot_tracks_fixed_workload_and_outcome_samples() {
        let metrics = RuntimeMetrics::default();
        metrics.observe_voice_admission_wait(
            VoiceAdmissionWorkload::Tts,
            VoiceAdmissionOutcome::Granted,
            200,
        );
        metrics.observe_voice_admission_wait(
            VoiceAdmissionWorkload::Llm,
            VoiceAdmissionOutcome::Refused,
            1000,
        );

        let snapshot = metrics.snapshot();
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["granted"]["count"],
            1
        );
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["granted"]["sum_ms"],
            200
        );
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["refused"]["count"],
            1
        );
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["refused"]["sum_ms"],
            1000
        );
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["llm"]["granted"]["count"],
            0
        );
        assert_eq!(
            snapshot["voice_admission_wait_ms"]["workloads"]["tts"]["refused"]["count"],
            0
        );
    }
}
