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

#[derive(Debug, serde::Serialize)]
pub(super) struct Sample<T> {
    pub item: String,
    #[serde(flatten)]
    pub metrics: T,
}
