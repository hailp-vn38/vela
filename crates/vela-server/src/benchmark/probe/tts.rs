use async_trait::async_trait;
use serde_json::json;

use super::{Probe, TargetMetrics};
use crate::benchmark::{
    BenchmarkErrorCategory, TtsBenchmarkMode, TtsRunMetrics,
    stats::summarize,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::providers::{TtsSelection, TtsWorker};

pub(in crate::benchmark) struct TtsProbe<'a> {
    pub worker: &'a mut dyn TtsWorker,
    pub selection: TtsSelection,
    pub mode: TtsBenchmarkMode,
}

#[async_trait]
impl Probe for TtsProbe<'_> {
    type Sample = TtsRunMetrics;

    async fn run_once(
        &mut self,
        item: &WorkloadItem,
    ) -> Result<Self::Sample, BenchmarkErrorCategory> {
        if !matches!(item.input, WorkloadInput::TtsBuiltin) {
            return Err(BenchmarkErrorCategory::Workload);
        }
        super::super::provider::tts::run_once(self.worker, &self.selection, self.mode)
    }

    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory> {
        self.worker
            .reset()
            .map_err(|_| BenchmarkErrorCategory::WorkerReset)
    }

    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics {
        TargetMetrics::Json(json!({
            "processing_ms": summarize(samples.iter().map(|s| s.processing_ms)),
            "pcm_chunks": summarize(samples.iter().map(|s| s.pcm_chunks as f64)),
            "provider_samples": summarize(samples.iter().map(|s| s.provider_samples as f64)),
            "provider_audio_duration_ms": summarize(samples.iter().map(|s| s.provider_audio_duration_ms)),
            "rtf": summarize(samples.iter().map(|s| s.rtf)),
            "ttfa_ms": summarize(samples.iter().filter_map(|s| s.ttfa_ms)),
            "first_packet_ms": summarize(samples.iter().filter_map(|s| s.first_packet_ms)),
            "synthesis_with_delivery_ms": summarize(samples.iter().filter_map(|s| s.synthesis_with_delivery_ms)),
            "delivery_total_ms": summarize(samples.iter().filter_map(|s| s.delivery_total_ms)),
            "packet_count": summarize(samples.iter().filter_map(|s| s.packet_count.map(|v| v as f64))),
            "opus_bytes": summarize(samples.iter().filter_map(|s| s.opus_bytes.map(|v| v as f64))),
            "delivery_audio_duration_ms": summarize(samples.iter().filter_map(|s| s.delivery_audio_duration_ms.map(|v| v as f64))),
        }))
    }
}
