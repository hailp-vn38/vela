use async_trait::async_trait;
use serde_json::json;

use super::{Probe, TargetMetrics};
use crate::benchmark::{
    BenchmarkErrorCategory, LlmRunMetrics,
    stats::summarize,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::providers::LlmProvider;

pub(in crate::benchmark) struct LlmProbe<'a> {
    pub provider: &'a dyn LlmProvider,
}

#[async_trait]
impl Probe for LlmProbe<'_> {
    type Sample = LlmRunMetrics;
    async fn run_once(
        &mut self,
        item: &WorkloadItem,
    ) -> Result<Self::Sample, BenchmarkErrorCategory> {
        let WorkloadInput::Llm(request) = &item.input else {
            return Err(BenchmarkErrorCategory::Workload);
        };
        let sample = crate::benchmark::provider::llm::run_llm_once(self.provider, request.clone())
            .await
            .map_err(|_| BenchmarkErrorCategory::Inference)?;
        if sample.ttft_ms.is_none() {
            return Err(BenchmarkErrorCategory::Qualification);
        }
        Ok(sample)
    }
    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory> {
        Ok(())
    }
    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics {
        TargetMetrics::Json(json!({
            "ttft_ms": summarize(samples.iter().filter_map(|s| s.ttft_ms)),
            "total_ms": summarize(samples.iter().map(|s| s.total_ms)),
            "text_delta_count": summarize(samples.iter().map(|s| s.text_delta_count as f64)),
            "output_chars": summarize(samples.iter().map(|s| s.output_chars as f64)),
            "tool_call_count": summarize(samples.iter().map(|s| s.tool_call_count as f64)),
        }))
    }
}
