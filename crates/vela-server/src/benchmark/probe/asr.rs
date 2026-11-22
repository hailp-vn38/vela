use async_trait::async_trait;
use serde_json::json;

use super::{Probe, TargetMetrics};
use crate::benchmark::{
    AsrFeedMode, AsrRunMetrics, BenchmarkErrorCategory,
    stats::summarize,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::providers::AsrProvider;

pub(in crate::benchmark) struct AsrProbe<'a> {
    pub provider: &'a dyn AsrProvider,
    pub feed: AsrFeedMode,
}

#[async_trait]
impl Probe for AsrProbe<'_> {
    type Sample = AsrRunMetrics;

    async fn run_once(
        &mut self,
        item: &WorkloadItem,
    ) -> Result<Self::Sample, BenchmarkErrorCategory> {
        let WorkloadInput::Asr(samples) = &item.input else {
            return Err(BenchmarkErrorCategory::Workload);
        };
        crate::benchmark::provider::asr::run_asr_once(self.provider, samples, self.feed)
    }

    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory> {
        Ok(())
    }

    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics {
        TargetMetrics::Json(json!({
            "session_open_ms": summarize(samples.iter().map(|s| s.session_open_ms)),
            "first_partial_compute_ms": summarize(samples.iter().filter_map(|s| s.first_partial_compute_ms)),
            "first_partial_wall_ms": summarize(samples.iter().filter_map(|s| s.first_partial_wall_ms)),
            "finish_ms": summarize(samples.iter().map(|s| s.finish_ms)),
            "compute_total_ms": summarize(samples.iter().map(|s| s.compute_total_ms)),
            "wall_total_ms": summarize(samples.iter().map(|s| s.wall_total_ms)),
            "audio_duration_ms": summarize(samples.iter().map(|s| s.audio_duration_ms)),
            "partial_count": summarize(samples.iter().map(|s| s.partial_count as f64)),
            "final_text_chars": summarize(samples.iter().map(|s| s.final_text_chars as f64)),
            "compute_rtf": summarize(samples.iter().map(|s| s.compute_total_ms / s.audio_duration_ms)),
        }))
    }
}
