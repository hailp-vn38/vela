//! Fixed-cardinality aggregate metrics of Voice Sessions: connecting, Template switches and
//! Admission Waits. No Device, Agent or provider identity is a label.
use crate::telemetry::duration::{DURATION_BOUNDS_MS, DurationHistogram, DurationTimer};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum SessionStage {
    Snapshot,
    WsAdmission,
    SwitchPrepare,
    SwitchCommit,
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
    /// The four turn stages count from the end of the user's speech.
    TurnAsrFinal,
    TurnLlmFirstText,
    TurnFirstPacket,
    TurnFirstAudio,
}
const STAGES: [&str; SessionStage::TurnFirstAudio as usize + 1] = [
    "snapshot",
    "ws_admission",
    "switch_prepare",
    "switch_commit",
    "ws_routing",
    "ws_runtime",
    "ws_external_mcp",
    "ws_speaker",
    "ws_pre_upgrade",
    "ws_hello_wait",
    "ws_hello_init",
    "ws_hello_send",
    "ws_connect",
    "turn_asr_final",
    "turn_llm_first_text",
    "turn_first_packet",
    "turn_first_audio",
];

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

#[derive(Default)]
pub struct SessionMetrics {
    switch_failures: AtomicU64,
    stages: [DurationHistogram; STAGES.len()],
    voice_admission_waits:
        [[DurationHistogram; VoiceAdmissionOutcome::ALL.len()]; VoiceAdmissionWorkload::ALL.len()],
}
impl SessionMetrics {
    pub(crate) fn switch_failed(&self) {
        self.switch_failures.fetch_add(1, Ordering::Relaxed);
    }
    pub(crate) fn observe(&self, stage: SessionStage, elapsed: Duration) {
        self.stages[stage as usize].observe(elapsed);
    }
    pub(crate) fn timer(&self, stage: SessionStage) -> DurationTimer {
        self.stages[stage as usize].timer()
    }
    pub(crate) fn observe_voice_admission_wait(
        &self,
        workload: VoiceAdmissionWorkload,
        outcome: VoiceAdmissionOutcome,
        waited_ms: u64,
    ) {
        self.voice_admission_waits[workload as usize][outcome as usize]
            .observe(Duration::from_millis(waited_ms));
    }
    /// Same layout as the provider runtime's snapshot, which the system summary merges it into.
    pub fn snapshot(&self) -> serde_json::Value {
        let stages: serde_json::Map<_, _> = STAGES
            .into_iter()
            .zip(&self.stages)
            .map(|(name, histogram)| (name.into(), histogram.snapshot()))
            .collect();
        let workloads: serde_json::Map<_, _> = VoiceAdmissionWorkload::ALL
            .into_iter()
            .map(|workload| {
                let outcomes: serde_json::Map<_, _> = VoiceAdmissionOutcome::ALL
                    .into_iter()
                    .map(|outcome| {
                        let waits = &self.voice_admission_waits[workload as usize];
                        (outcome.label().into(), waits[outcome as usize].snapshot())
                    })
                    .collect();
                (workload.label().into(), outcomes.into())
            })
            .collect();
        serde_json::json!({
            "counters": {"switch_failure": self.switch_failures.load(Ordering::Relaxed)},
            "duration_ms": {"upper_bounds": DURATION_BOUNDS_MS, "phases": stages},
            "voice_admission_wait_ms": {
                "upper_bounds": DURATION_BOUNDS_MS,
                "workloads": workloads,
            },
        })
    }
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
