use super::{
    BenchmarkErrorCategory,
    probe::{Probe, Sample, TargetMetrics},
    workload::WorkloadItem,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunPolicy {
    pub warmup_runs: usize,
    pub runs: usize,
}

impl RunPolicy {
    pub fn new(warmup_runs: usize, runs: usize) -> Result<Self, BenchmarkErrorCategory> {
        if runs == 0 {
            return Err(BenchmarkErrorCategory::Config);
        }
        Ok(Self { warmup_runs, runs })
    }
}

impl Default for RunPolicy {
    fn default() -> Self {
        Self {
            warmup_runs: 1,
            runs: 5,
        }
    }
}

#[derive(Debug)]
pub(super) struct RunResult<T> {
    pub warmup_runs: usize,
    pub runs: usize,
    pub samples: Vec<Sample<T>>,
    pub metrics: TargetMetrics,
}

pub(super) async fn run<P: Probe>(
    probe: &mut P,
    items: &[WorkloadItem],
    policy: RunPolicy,
) -> Result<RunResult<P::Sample>, BenchmarkErrorCategory> {
    if items.is_empty() {
        return Err(BenchmarkErrorCategory::Workload);
    }

    for _ in 0..policy.warmup_runs {
        for item in items {
            let result = probe.run_once(item).await;
            let reset = probe.reset();
            match result {
                Err(_) => return Err(BenchmarkErrorCategory::Warmup),
                Ok(_) => reset?,
            }
        }
    }

    let mut samples = Vec::with_capacity(policy.runs.saturating_mul(items.len()));
    for _ in 0..policy.runs {
        for item in items {
            let result = probe.run_once(item).await;
            let reset = probe.reset();
            match result {
                Err(error) => return Err(error),
                Ok(metrics) => {
                    reset?;
                    samples.push(Sample {
                        item: item.id.clone(),
                        metrics,
                    });
                }
            }
        }
    }

    let raw_samples = samples
        .iter()
        .map(|sample| &sample.metrics)
        .collect::<Vec<_>>();
    let metrics = P::summarize(&raw_samples);
    Ok(RunResult {
        warmup_runs: policy.warmup_runs,
        runs: policy.runs,
        samples,
        metrics,
    })
}
