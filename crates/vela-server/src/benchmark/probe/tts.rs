use super::{Probe, TargetMetrics};
use crate::benchmark::{
    BenchmarkErrorCategory, TtsBenchmarkMode, TtsRunMetrics,
    report::{TtsDeliveryMetrics, TtsProviderMetrics},
    stats::summarize,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::providers::{TtsSelection, TtsWorker};
use async_trait::async_trait;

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
        let WorkloadInput::Tts(text) = &item.input else {
            return Err(BenchmarkErrorCategory::Workload);
        };
        super::off_runtime(|| {
            super::super::provider::tts::run_once(self.worker, &self.selection, self.mode, text)
        })
    }

    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory> {
        self.worker
            .reset()
            .map_err(|_| BenchmarkErrorCategory::WorkerReset)
    }

    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics {
        let processing_ms = summarize(samples.iter().map(|s| s.processing_ms));
        let pcm_chunks = summarize(samples.iter().map(|s| s.pcm_chunks as f64));
        let provider_samples = summarize(samples.iter().map(|s| s.provider_samples as f64));
        let provider_audio_duration_ms =
            summarize(samples.iter().map(|s| s.provider_audio_duration_ms));
        let rtf = summarize(samples.iter().map(|s| s.rtf));
        if samples
            .first()
            .is_some_and(|sample| sample.mode == TtsBenchmarkMode::Delivery)
        {
            TargetMetrics::TtsDelivery(TtsDeliveryMetrics {
                processing_ms,
                pcm_chunks,
                provider_samples,
                provider_audio_duration_ms,
                rtf,
                first_packet_ms: summarize(samples.iter().filter_map(|s| s.first_packet_ms)),
                synthesis_with_delivery_ms: summarize(
                    samples.iter().filter_map(|s| s.synthesis_with_delivery_ms),
                ),
                delivery_total_ms: summarize(samples.iter().filter_map(|s| s.delivery_total_ms)),
                packet_count: summarize(
                    samples
                        .iter()
                        .filter_map(|s| s.packet_count.map(|v| v as f64)),
                ),
                opus_bytes: summarize(
                    samples
                        .iter()
                        .filter_map(|s| s.opus_bytes.map(|v| v as f64)),
                ),
                delivery_audio_duration_ms: summarize(
                    samples
                        .iter()
                        .filter_map(|s| s.delivery_audio_duration_ms.map(|v| v as f64)),
                ),
            })
        } else {
            TargetMetrics::TtsProvider(TtsProviderMetrics {
                processing_ms,
                pcm_chunks,
                provider_samples,
                provider_audio_duration_ms,
                rtf,
                ttfa_ms: summarize(samples.iter().filter_map(|s| s.ttfa_ms)),
            })
        }
    }
}
