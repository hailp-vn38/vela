use super::{
    AsrFeedMode, TtsBenchmarkMode, run_asr_provider, run_llm_provider, run_tts_benchmark,
    run_vad_provider,
};
use crate::{
    audio::PcmF32Mono,
    providers::llm::{LlmEventStream, LlmRequest, ToolCall},
    providers::{
        AsrError, AsrEvent, AsrProvider, AsrResult, AsrSession, LlmEvent, LlmProvider, TtsError,
        TtsSynthesisRequest, TtsWorker, VadError, VadInput, VadProbability, VadProvider,
        VadSession,
    },
};
use std::sync::atomic::AtomicBool;

use super::{
    BenchmarkErrorCategory as Category,
    probe::{Probe, TargetMetrics},
    run::{RunPolicy, run},
    workload::{WorkloadInput, WorkloadItem},
};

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
        TargetMetrics::Json(serde_json::json!({"count": samples.len()}))
    }
}

fn fake_items(count: usize) -> Vec<WorkloadItem> {
    (0..count)
        .map(|id| WorkloadItem {
            id: id.to_string(),
            input: WorkloadInput::TtsBuiltin,
        })
        .collect()
}

#[tokio::test]
async fn common_run_excludes_warmups_and_returns_runs_times_items_samples() {
    let items = fake_items(3);
    let mut probe = FakeProbe {
        fail_run: None,
        fail_reset: None,
        calls: 0,
    };
    let result = run(&mut probe, &items, RunPolicy::new(2, 4).unwrap())
        .await
        .unwrap();
    assert_eq!(probe.calls, 18);
    assert_eq!(result.samples.len(), 12);
    assert_eq!(result.samples[0].item, "0");
    assert_eq!(result.samples[1].item, "1");
}

#[tokio::test]
async fn common_run_maps_failed_warmup_even_when_reset_also_fails() {
    let items = fake_items(1);
    let mut probe = FakeProbe {
        fail_run: Some(Category::Inference),
        fail_reset: Some(Category::WorkerReset),
        calls: 0,
    };
    assert_eq!(
        run(&mut probe, &items, RunPolicy::new(1, 1).unwrap())
            .await
            .unwrap_err(),
        Category::Warmup
    );
}

#[tokio::test]
async fn common_run_reports_reset_failure_after_successful_run() {
    let items = fake_items(1);
    let mut probe = FakeProbe {
        fail_run: None,
        fail_reset: Some(Category::WorkerReset),
        calls: 0,
    };
    assert_eq!(
        run(&mut probe, &items, RunPolicy::new(0, 1).unwrap())
            .await
            .unwrap_err(),
        Category::WorkerReset
    );
}

#[test]
fn run_policy_rejects_zero_measured_runs() {
    assert_eq!(RunPolicy::new(0, 0), Err(Category::Config));
    assert_eq!(
        RunPolicy::default(),
        RunPolicy {
            warmup_runs: 1,
            runs: 5
        }
    );
}

#[test]
fn summarize_returns_none_when_there_are_no_samples() {
    assert!(super::summarize(std::iter::empty()).is_none());
}

#[test]
fn summarize_omits_percentiles_until_the_sample_threshold_is_met() {
    let five = super::summarize((1..=5).map(f64::from)).unwrap();
    let five_json = serde_json::to_value(&five).unwrap();
    assert!(five_json.get("p95").is_none());
    assert!(five_json.get("p99").is_none());

    let twenty = super::summarize((1..=20).map(f64::from)).unwrap();
    assert_eq!(twenty.p95, Some(19.0));
    assert_eq!(twenty.p99, None);

    let hundred = super::summarize((1..=100).map(f64::from)).unwrap();
    assert_eq!(hundred.p95, Some(95.0));
    assert_eq!(hundred.p99, Some(99.0));
}

#[test]
fn summarize_keeps_even_sample_median_as_the_mean_of_the_middle_pair() {
    let summary = super::summarize([1.0, 2.0, 8.0, 9.0].into_iter()).unwrap();
    assert_eq!(summary.p50, 2.0);
    assert_eq!(summary.median, 5.0);
}

struct Worker {
    syntheses: usize,
    resets: usize,
}
impl TtsWorker for Worker {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        callback: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.syntheses += 1;
        callback(PcmF32Mono::new(vec![0.25; 2880], 48000))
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
    };
    let items = [WorkloadItem {
        id: "sample".into(),
        input: WorkloadInput::TtsBuiltin,
    }];
    let mut probe = super::probe::tts::TtsProbe {
        worker: &mut worker,
        selection: crate::providers::TtsSelection::Default,
        mode: TtsBenchmarkMode::Delivery,
    };
    let report = run(&mut probe, &items, RunPolicy::new(1, 2).unwrap())
        .await
        .unwrap();
    assert_eq!(worker.syntheses, 3);
    assert_eq!(worker.resets, 3);
    assert_eq!(report.samples.len(), 2);
    assert!(
        report
            .samples
            .iter()
            .all(|s| s.metrics.opus_bytes.is_some_and(|bytes| bytes > 0))
    );
    assert!(
        report
            .samples
            .iter()
            .all(|s| s.metrics.delivery_total_ms.is_some())
    );
}

#[tokio::test]
async fn invalid_pcm_is_rejected() {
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
    assert!(
        run_tts_benchmark(
            &mut worker,
            &crate::providers::TtsSelection::Default,
            TtsBenchmarkMode::Provider,
            0,
            1,
        )
        .await
        .is_err()
    );
}

struct Asr;
struct AsrSessionFake;
impl AsrProvider for Asr {
    fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
        Ok(Box::new(AsrSessionFake))
    }
}
impl AsrSession for AsrSessionFake {
    fn push_pcm(&mut self, pcm: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
        assert_eq!(pcm.samples().len(), 960);
        Ok(vec![AsrEvent::Partial("partial".into())])
    }
    fn finish(&mut self) -> Result<AsrResult, AsrError> {
        Ok(AsrResult::new("final"))
    }
    fn cancel(&mut self) {}
}

#[tokio::test]
async fn asr_runner_uses_canonical_frames_and_rejects_a_partial_frame() {
    let report = run_asr_provider(&Asr, &vec![0.0; 1_920], AsrFeedMode::Burst)
        .await
        .unwrap();
    assert_eq!(report.partial_count, 2);
    assert_eq!(report.final_text_chars, 5);
    assert!(
        run_asr_provider(&Asr, &vec![0.0; 961], AsrFeedMode::Burst)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn asr_runner_classifies_open_and_empty_final_text_failures() {
    struct CannotOpen;
    impl AsrProvider for CannotOpen {
        fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
            Err(AsrError::Failed("private provider detail".into()))
        }
    }
    assert_eq!(
        run_asr_provider(&CannotOpen, &vec![0.0; 960], AsrFeedMode::Burst)
            .await
            .unwrap_err(),
        Category::SessionOpen
    );

    struct EmptyFinal;
    struct EmptyFinalSession;
    impl AsrProvider for EmptyFinal {
        fn open(&self) -> Result<Box<dyn AsrSession>, AsrError> {
            Ok(Box::new(EmptyFinalSession))
        }
    }
    impl AsrSession for EmptyFinalSession {
        fn push_pcm(&mut self, _: &PcmF32Mono) -> Result<Vec<AsrEvent>, AsrError> {
            Ok(vec![])
        }
        fn finish(&mut self) -> Result<AsrResult, AsrError> {
            Ok(AsrResult::new("  "))
        }
        fn cancel(&mut self) {}
    }
    assert_eq!(
        run_asr_provider(&EmptyFinal, &vec![0.0; 960], AsrFeedMode::Burst)
            .await
            .unwrap_err(),
        Category::Qualification
    );
}

struct Vad;
struct VadSessionFake;
impl VadProvider for Vad {
    fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
        Ok(Box::new(VadSessionFake))
    }
    fn adapter(&self) -> &'static str {
        "fake"
    }
}
impl VadSession for VadSessionFake {
    fn push(&mut self, input: VadInput) -> Result<VadProbability, VadError> {
        assert_eq!(input.pcm.len(), 512);
        Ok(VadProbability {
            start_sample: input.start_sample,
            end_sample: input.start_sample + 512,
            probability: 0.5,
        })
    }
    fn reset(&mut self) -> Result<(), VadError> {
        Ok(())
    }
}

#[tokio::test]
async fn vad_runner_reports_every_canonical_frame_and_rejects_a_partial_frame() {
    let report = run_vad_provider(&Vad, &vec![0.0; 1_024]).await.unwrap();
    assert_eq!(report.frame_latencies_us.len(), 2);
    assert!(report.frames_per_second > 0.0);
    assert!(run_vad_provider(&Vad, &vec![0.0; 513]).await.is_err());
}

#[tokio::test]
async fn vad_runner_rejects_a_provider_that_mutates_the_input_timeline() {
    struct InvalidTimeline;
    struct InvalidTimelineSession;
    impl VadProvider for InvalidTimeline {
        fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
            Ok(Box::new(InvalidTimelineSession))
        }
        fn adapter(&self) -> &'static str {
            "invalid-timeline"
        }
    }
    impl VadSession for InvalidTimelineSession {
        fn push(&mut self, _: VadInput) -> Result<VadProbability, VadError> {
            Ok(VadProbability {
                start_sample: 1,
                end_sample: 513,
                probability: 0.5,
            })
        }
        fn reset(&mut self) -> Result<(), VadError> {
            Ok(())
        }
    }
    assert_eq!(
        run_vad_provider(&InvalidTimeline, &vec![0.0; 512])
            .await
            .unwrap_err(),
        Category::Qualification
    );
}

#[tokio::test]
async fn vad_runner_classifies_session_open_failures_without_provider_text() {
    struct CannotOpen;
    impl VadProvider for CannotOpen {
        fn open(&self) -> Result<Box<dyn VadSession>, VadError> {
            Err(VadError::Failed("private provider detail".into()))
        }
        fn adapter(&self) -> &'static str {
            "cannot-open"
        }
    }
    assert_eq!(
        run_vad_provider(&CannotOpen, &vec![0.0; 512])
            .await
            .unwrap_err(),
        Category::SessionOpen
    );
}

struct Llm;
#[async_trait::async_trait]
impl LlmProvider for Llm {
    fn adapter(&self) -> &'static str {
        "fake"
    }
    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, crate::providers::LlmError> {
        Ok(Box::pin(futures_util::stream::iter([
            Ok(LlmEvent::TextDelta("   ".into())),
            Ok(LlmEvent::ToolCall(ToolCall {
                id: "call-1".into(),
                name: "noop".into(),
                arguments: serde_json::json!({}),
            })),
            Ok(LlmEvent::TextDelta("xin chào".into())),
            Ok(LlmEvent::Finished),
        ])))
    }
}

#[tokio::test]
async fn llm_runner_uses_first_non_empty_text_delta_for_ttft() {
    let report = run_llm_provider(&Llm, LlmRequest::from("hello"))
        .await
        .unwrap();
    assert!(report.ttft_ms.is_some());
    assert_eq!(report.text_delta_count, 2);
    assert_eq!(report.output_chars, 11);
    assert_eq!(report.tool_call_count, 1);
}

#[tokio::test]
async fn kokoro_24khz_delivery_measures_real_duration_and_canonical_packets() {
    struct KokoroWorker;
    impl TtsWorker for KokoroWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            callback: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            callback(PcmF32Mono::new(vec![0.25; 1440], 24000))
        }
        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }
    let mut worker = KokoroWorker;
    let items = [WorkloadItem {
        id: "kokoro".into(),
        input: WorkloadInput::TtsBuiltin,
    }];
    let mut probe = super::probe::tts::TtsProbe {
        worker: &mut worker,
        selection: crate::providers::TtsSelection::Default,
        mode: TtsBenchmarkMode::Delivery,
    };
    let report = run(&mut probe, &items, RunPolicy::new(1, 2).unwrap())
        .await
        .unwrap();
    assert!(
        report
            .samples
            .iter()
            .all(|sample| sample.metrics.provider_audio_duration_ms == 60.0)
    );
    assert!(
        report
            .samples
            .iter()
            .all(|sample| sample.metrics.packet_count.is_some_and(|count| count > 0))
    );
}
