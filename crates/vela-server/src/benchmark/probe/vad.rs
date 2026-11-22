use async_trait::async_trait;
use serde_json::json;

use super::{Probe, TargetMetrics};
use crate::benchmark::{
    BenchmarkErrorCategory, VadRunMetrics,
    stats::summarize,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::providers::VadProvider;

pub(in crate::benchmark) struct VadProbe<'a> {
    pub provider: &'a dyn VadProvider,
}

#[async_trait]
impl Probe for VadProbe<'_> {
    type Sample = VadRunMetrics;
    async fn run_once(
        &mut self,
        item: &WorkloadItem,
    ) -> Result<Self::Sample, BenchmarkErrorCategory> {
        let WorkloadInput::Vad(samples) = &item.input else {
            return Err(BenchmarkErrorCategory::Workload);
        };
        crate::benchmark::provider::vad::run_vad_once(self.provider, samples)
    }
    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory> {
        Ok(())
    }
    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics {
        TargetMetrics::Json(json!({
            "session_open_ms": summarize(samples.iter().map(|s| s.session_open_ms)),
            "frame_latency_us": summarize(samples.iter().flat_map(|s| s.frame_latencies_us.iter().copied())),
            "frames_per_second": summarize(samples.iter().map(|s| s.frames_per_second)),
            "compute_rtf": summarize(samples.iter().map(|s| s.compute_rtf)),
        }))
    }
}
