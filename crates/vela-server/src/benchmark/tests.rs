use super::{
    BenchmarkErrorCategory as Category, RunPolicy, TtsBenchmarkMode,
    probe::{Probe, TargetMetrics},
    report::TtsDeliveryMetrics,
    run::run,
    workload::{WorkloadInput, WorkloadItem},
};
use crate::audio::PcmF32Mono;
use crate::providers::{TtsError, TtsSelection, TtsSynthesisRequest, TtsWorker};
use std::sync::atomic::AtomicBool;

struct FakeProbe {
    fail_run: Option<Category>,
    fail_reset: Option<Category>,
    calls: usize,
}
#[async_trait::async_trait]
impl Probe for FakeProbe {
    type Sample = usize;
    async fn run_once(&mut self, _: &WorkloadItem) -> Result<usize, Category> {
        self.calls += 1;
        self.fail_run.map_or(Ok(self.calls), Err)
    }
    fn reset(&mut self) -> Result<(), Category> {
        self.fail_reset.map_or(Ok(()), Err)
    }
    fn summarize(samples: &[&usize]) -> TargetMetrics {
        TargetMetrics::Llm(super::report::LlmMetrics {
            ttft_ms: None,
            total_ms: Some(super::summarize(samples.iter().map(|s| **s as f64)).unwrap()),
            text_delta_count: None,
            output_chars: None,
            tool_call_count: None,
        })
    }
}
fn items(count: usize) -> Vec<WorkloadItem> {
    (0..count)
        .map(|id| WorkloadItem {
            id: id.to_string(),
            input: WorkloadInput::Tts("sample".into()),
        })
        .collect()
}

#[tokio::test]
async fn common_run_excludes_warmups_and_returns_runs_times_items_samples() {
    let mut probe = FakeProbe {
        fail_run: None,
        fail_reset: None,
        calls: 0,
    };
    let result = run(&mut probe, &items(3), RunPolicy::new(2, 4).unwrap())
        .await
        .unwrap();
    assert_eq!(probe.calls, 18);
    assert_eq!(result.samples.len(), 12);
    assert_eq!(result.samples[0].item, "0");
}

#[tokio::test]
async fn common_run_prefers_warmup_failure_to_reset_failure() {
    let mut probe = FakeProbe {
        fail_run: Some(Category::Inference),
        fail_reset: Some(Category::WorkerReset),
        calls: 0,
    };
    assert_eq!(
        run(&mut probe, &items(1), RunPolicy::new(1, 1).unwrap())
            .await
            .unwrap_err(),
        Category::Warmup
    );
}

#[tokio::test]
async fn common_run_reports_reset_failure_after_successful_run() {
    let mut probe = FakeProbe {
        fail_run: None,
        fail_reset: Some(Category::WorkerReset),
        calls: 0,
    };
    assert_eq!(
        run(&mut probe, &items(1), RunPolicy::new(0, 1).unwrap())
            .await
            .unwrap_err(),
        Category::WorkerReset
    );
}

#[test]
fn run_policy_and_summarize_keep_boundary_rules() {
    assert_eq!(RunPolicy::new(0, 0), Err(Category::Config));
    assert_eq!(
        RunPolicy::default(),
        RunPolicy {
            warmup_runs: 1,
            runs: 5
        }
    );
    assert!(super::summarize(std::iter::empty()).is_none());
    let five = super::summarize((1..=5).map(f64::from)).unwrap();
    assert!(serde_json::to_value(five).unwrap().get("p95").is_none());
    let twenty = super::summarize((1..=20).map(f64::from)).unwrap();
    assert_eq!(twenty.p95, Some(19.0));
    assert_eq!(twenty.p99, None);
    assert_eq!(twenty.median, 10.5);
    assert_eq!(twenty.p50, 10.0);
    let hundred = super::summarize((1..=100).map(f64::from)).unwrap();
    assert_eq!(hundred.p99, Some(99.0));
}

struct Worker {
    syntheses: usize,
    resets: usize,
    samples: usize,
    rate: u32,
}
impl TtsWorker for Worker {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        callback: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.syntheses += 1;
        callback(PcmF32Mono::new(vec![0.25; self.samples], self.rate))
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        self.resets += 1;
        Ok(())
    }
}

#[tokio::test]
async fn delivery_excludes_warmup_and_reports_canonical_packets() {
    let mut worker = Worker {
        syntheses: 0,
        resets: 0,
        samples: 2880,
        rate: 48000,
    };
    let mut probe = super::probe::tts::TtsProbe {
        worker: &mut worker,
        selection: TtsSelection::Default,
        mode: TtsBenchmarkMode::Delivery,
    };
    let result = run(&mut probe, &items(1), RunPolicy::new(1, 2).unwrap())
        .await
        .unwrap();
    assert_eq!(worker.syntheses, 3);
    assert_eq!(worker.resets, 3);
    assert_eq!(result.samples.len(), 2);
    assert!(
        result
            .samples
            .iter()
            .all(|sample| sample.metrics.packet_count.is_some_and(|n| n > 0))
    );
    assert!(
        result
            .samples
            .iter()
            .all(|sample| sample.metrics.delivery_total_ms.is_some())
    );
    let TargetMetrics::TtsDelivery(TtsDeliveryMetrics {
        synthesis_with_delivery_ms,
        delivery_total_ms,
        ..
    }) = result.metrics
    else {
        panic!("TTS probe must produce TTS metrics")
    };
    assert!(synthesis_with_delivery_ms.is_some());
    assert!(delivery_total_ms.is_some());
}

#[tokio::test]
async fn kokoro_24khz_delivery_measures_real_duration_and_canonical_packets() {
    let mut worker = Worker {
        syntheses: 0,
        resets: 0,
        samples: 1440,
        rate: 24000,
    };
    let mut probe = super::probe::tts::TtsProbe {
        worker: &mut worker,
        selection: TtsSelection::Default,
        mode: TtsBenchmarkMode::Delivery,
    };
    let result = run(&mut probe, &items(1), RunPolicy::new(0, 1).unwrap())
        .await
        .unwrap();
    assert_eq!(result.samples[0].metrics.provider_audio_duration_ms, 60.0);
    assert!(
        result.samples[0]
            .metrics
            .packet_count
            .is_some_and(|count| count > 0)
    );
}

#[tokio::test]
async fn tts_probe_rejects_invalid_pcm_at_the_run_interface() {
    struct Invalid;
    impl TtsWorker for Invalid {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            callback: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            callback(PcmF32Mono::new(vec![f32::NAN], 48000))
        }
        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }
    let mut worker = Invalid;
    let mut probe = super::probe::tts::TtsProbe {
        worker: &mut worker,
        selection: TtsSelection::Default,
        mode: TtsBenchmarkMode::Provider,
    };
    assert_eq!(
        run(&mut probe, &items(1), RunPolicy::new(0, 1).unwrap())
            .await
            .unwrap_err(),
        Category::InvalidPcm
    );
}
