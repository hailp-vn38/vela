use async_trait::async_trait;
use serde::Serialize;

use super::{BenchmarkErrorCategory, workload::WorkloadItem};

pub(super) mod asr;
pub(super) mod llm;
pub(super) mod tts;
pub(super) mod vad;

#[async_trait]
pub(super) trait Probe: Send {
    type Sample: Serialize + Send;

    async fn run_once(
        &mut self,
        item: &WorkloadItem,
    ) -> Result<Self::Sample, BenchmarkErrorCategory>;

    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory>;

    fn summarize(samples: &[&Self::Sample]) -> TargetMetrics;
}

pub(super) use super::report::TargetMetrics;

/// Runs a blocking provider call on a scoped thread outside the async runtime, so a
/// remote adapter that blocks on its own runtime does not nest inside this one.
pub(super) fn off_runtime<T: Send>(call: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        scope
            .spawn(call)
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

#[derive(Debug, serde::Serialize)]
pub(super) struct Sample<T> {
    pub item: String,
    #[serde(flatten)]
    pub metrics: T,
}
