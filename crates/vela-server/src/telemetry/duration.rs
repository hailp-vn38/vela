//! Fixed-bucket duration histograms shared by the aggregate metrics of the system summary.
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(crate) const DURATION_BOUNDS_MS: [u64; 15] = [
    1, 5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 30000, 60000, 120000,
];

#[derive(Default, Serialize)]
struct Summary {
    count: u64,
    sum_ms: u64,
    buckets: [u64; DURATION_BOUNDS_MS.len() + 1],
}

#[derive(Clone, Default)]
pub(crate) struct DurationHistogram(Arc<Mutex<Summary>>);

impl DurationHistogram {
    pub(crate) fn observe(&self, elapsed: Duration) {
        let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        let bucket = DURATION_BOUNDS_MS
            .iter()
            .position(|bound| ms <= *bound)
            .unwrap_or(DURATION_BOUNDS_MS.len());
        let mut summary = self.0.lock().expect("duration histogram poisoned");
        summary.count = summary.count.saturating_add(1);
        summary.sum_ms = summary.sum_ms.saturating_add(ms);
        summary.buckets[bucket] = summary.buckets[bucket].saturating_add(1);
    }

    /// Observes the time until the timer is dropped.
    pub(crate) fn timer(&self) -> DurationTimer {
        DurationTimer {
            histogram: self.clone(),
            started: Instant::now(),
        }
    }

    pub(crate) fn snapshot(&self) -> serde_json::Value {
        serde_json::to_value(&*self.0.lock().expect("duration histogram poisoned"))
            .expect("safe metric serialization")
    }
}

pub struct DurationTimer {
    histogram: DurationHistogram,
    started: Instant,
}
impl Drop for DurationTimer {
    fn drop(&mut self) {
        self.histogram.observe(self.started.elapsed());
    }
}
