//! Provider benchmark preparation, execution, and reporting interface.
mod error;
mod prepare;
mod probe;
mod provider;
mod report;
mod run;
mod sink;
mod stats;
mod workload;

pub use error::BenchmarkErrorCategory;
pub use prepare::{PreparedBenchmark, Target, prepare};
pub use provider::asr::AsrFeedMode;
pub use report::{
    AsrRunMetrics, ColdMetrics, LlmRunMetrics, MetricSummary, Report, TargetMetrics,
    TtsBenchmarkMode, TtsRunMetrics, VadRunMetrics,
};
pub use run::RunPolicy;
pub use sink::ReportSink;
pub use stats::summarize;
pub use workload::{TTS_WORKLOAD_VERSION, Workload};

#[cfg(test)]
mod tests;
