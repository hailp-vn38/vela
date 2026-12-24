use super::*;
use crate::providers::{TtsError, TtsProvider};
use std::time::Duration;

#[test]
fn tts_shutdown_closes_waiting_voice_admission() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(FailingTts(|| TtsError::RemoteTask, false)),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid TTS runtime");
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let mut waiting = match runtime
        .admission
        .admit_voice(now, now + Duration::from_secs(1))
    {
        crate::workers::VoiceAdmission::Waiting(waiting) => waiting,
        _ => panic!("occupied TTS quota should create a wait"),
    };

    assert!(!runtime.shutdown_acknowledged());
    assert!(matches!(
        waiting.poll(now + Duration::from_millis(1)),
        crate::workers::AdmissionWaitPoll::Refused
    ));
    drop(held);
    assert!(runtime.shutdown_acknowledged());
}

struct FailingTts(fn() -> TtsError, bool);
impl TtsProvider for FailingTts {
    fn adapter(&self) -> &'static str {
        "failing"
    }
    fn open_worker(&self) -> Result<Box<dyn crate::providers::TtsWorker>, TtsError> {
        Ok(Box::new(Self(self.0, self.1)))
    }
    fn validate_diagnostic(&self, _: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        if self.1 { Err((self.0)()) } else { Ok(()) }
    }
}
impl crate::providers::TtsWorker for FailingTts {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        Err((self.0)())
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[tokio::test]
async fn tts_diagnostic_preserves_worker_and_validation_failure_causes() {
    use crate::services::provider_diagnostic::{
        ProviderDiagnosticFailureCause as Cause, ProviderDiagnosticOperation,
        ProviderDiagnosticOperationError,
    };
    let cases: [(fn() -> TtsError, Cause); 6] = [
        (
            || TtsError::UnsupportedVoice("private-voice".into()),
            Cause::UnsupportedVoice,
        ),
        (
            || TtsError::UnsupportedLanguage("private-language".into()),
            Cause::UnsupportedLanguage,
        ),
        (|| TtsError::RemoteConnection, Cause::Upstream),
        (|| TtsError::RemoteTask, Cause::Upstream),
        (|| TtsError::RemoteTimeout, Cause::Timeout),
        (
            || TtsError::TemporaryAudio("/private/path/secret".into()),
            Cause::Unknown,
        ),
    ];
    for (error, cause) in cases {
        for validation in [false, true] {
            let runtime = Arc::new(
                TtsWorkerRuntime::retained(
                    Arc::new(FailingTts(error, validation)),
                    WorkerRuntimeConfig::default(),
                )
                .expect("valid test worker runtime configuration"),
            );
            for _ in 0..2 {
                let mut operation = runtime.diagnostic(TtsDiagnosticRequest {
                    text: "hello".into(),
                    voice: None,
                    language: None,
                });
                assert_eq!(
                    operation
                        .execute(tokio_util::sync::CancellationToken::new())
                        .await
                        .err(),
                    Some(ProviderDiagnosticOperationError::Failed(cause))
                );
                operation.cancel_exact();
                assert!(operation.await_terminal_acknowledgement().await);
                assert_eq!(runtime.active_leases(), 0);
            }
        }
    }
}

struct ControlledTts {
    chunks: Arc<Mutex<mpsc::Receiver<usize>>>,
    emitted: mpsc::Sender<()>,
}
impl TtsProvider for ControlledTts {
    fn adapter(&self) -> &'static str {
        "controlled"
    }
    fn open_worker(
        &self,
    ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
        let captured_chunks = self.chunks.clone();
        let captured_emitted = self.emitted.clone();

        Ok(crate::providers::tts::test_support::worker(
            move |_request, _original, _cancelled, on_pcm| {
                while let Ok(samples) = captured_chunks.lock().unwrap().recv() {
                    on_pcm(PcmF32Mono::new(vec![0.1; samples], 48_000))?;
                    captured_emitted.send(()).unwrap();
                }
                Ok(())
            },
        ))
    }
}
fn fixture() -> (TtsWorkerRuntime, mpsc::Sender<usize>, mpsc::Receiver<()>) {
    let (chunks_tx, chunks_rx) = mpsc::channel();
    let (emitted_tx, emitted_rx) = mpsc::channel();
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ControlledTts {
            chunks: Arc::new(Mutex::new(chunks_rx)),
            emitted: emitted_tx,
        }),
        WorkerRuntimeConfig {
            max_workers: 1,
            final_timeout: Duration::from_secs(15),
            cleanup_grace: Duration::from_secs(5),
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    (runtime, chunks_tx, emitted_rx)
}
fn emit(chunks: &mpsc::Sender<usize>, emitted: &mpsc::Receiver<()>, samples: usize) {
    chunks.send(samples).unwrap();
    emitted.recv_timeout(Duration::from_secs(2)).unwrap();
}

#[tokio::test(start_paused = true)]
async fn voice_stall_times_out_after_last_pcm_progress() {
    let (runtime, chunks, emitted) = fixture();
    let lease = runtime.start("fixture".into()).unwrap();
    tokio::time::advance(Duration::from_secs(10)).await;
    emit(&chunks, &emitted, 96);
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::Pcm(_))
    ));
    tokio::time::advance(Duration::from_secs(14)).await;
    assert!(runtime.poll(lease).unwrap().is_none());
    tokio::time::advance(Duration::from_secs(1)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::TimedOut)
    ));
    tokio::time::advance(Duration::from_secs(5)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::CleanupTimedOut)
    ));
}

#[tokio::test(start_paused = true)]
async fn voice_without_first_pcm_still_times_out_from_acceptance() {
    let (runtime, _chunks, _emitted) = fixture();
    let lease = runtime.start("fixture".into()).unwrap();
    tokio::time::advance(Duration::from_secs(15)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::TimedOut)
    ));
}

#[tokio::test(start_paused = true)]
async fn empty_pcm_does_not_extend_voice_timeout() {
    let (runtime, chunks, emitted) = fixture();
    let lease = runtime.start("fixture".into()).unwrap();
    tokio::time::advance(Duration::from_secs(10)).await;
    emit(&chunks, &emitted, 0);
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::Pcm(_))
    ));
    tokio::time::advance(Duration::from_secs(5)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::TimedOut)
    ));
}

#[tokio::test(start_paused = true)]
async fn diagnostic_pcm_does_not_extend_absolute_timeout() {
    let (runtime, chunks, emitted) = fixture();
    let lease = runtime
        .start_diagnostic(TtsDiagnosticRequest {
            text: "fixture".into(),
            voice: None,
            language: None,
        })
        .unwrap();
    tokio::time::advance(Duration::from_secs(10)).await;
    emit(&chunks, &emitted, 96);
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::Pcm(_))
    ));
    tokio::time::advance(Duration::from_secs(5)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::TimedOut)
    ));
}

#[tokio::test(start_paused = true)]
async fn queued_voice_pcm_does_not_charge_backpressure_as_a_stall() {
    let (runtime, chunks, emitted) = fixture();
    let lease = runtime.start("fixture".into()).unwrap();
    emit(&chunks, &emitted, 96);
    // SpeechOutput stops polling at its audio high-water mark while playback drains.
    tokio::time::advance(Duration::from_secs(30)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::Pcm(_))
    ));
    assert!(runtime.poll(lease).unwrap().is_none());
    tokio::time::advance(Duration::from_secs(15)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::TimedOut)
    ));
}

#[test]
fn core_background_tts_must_not_borrow_reserved_voice_slot() {
    let (runtime, _chunks, _emitted) = fixture();
    assert!(!runtime.has_background_capacity());
    assert!(matches!(
        runtime.start_background("job".into(), TtsSelection::Default),
        Err(TtsWorkerError::Capacity)
    ));
    assert!(runtime.start("voice".into()).is_ok());
}

#[test]
fn background_start_leaves_a_worker_for_voice_when_the_pool_is_narrower_than_the_quota() {
    for (pool, eligible) in [(1, false), (2, true)] {
        let runtime = TtsWorkerRuntime::retained_with_admission_and_binding(
            Arc::new(ShortTts),
            WorkerRuntimeConfig {
                max_workers: pool,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
            ProviderRuntimeAdmission::new(3, 1),
            TtsSelection::Default,
        )
        .expect("valid test worker runtime configuration");
        assert_eq!(runtime.has_background_capacity(), eligible);
        if eligible {
            // A lease holds its worker until it is polled to the end.
            runtime.start("voice".into()).unwrap();
        }
        assert!(matches!(
            runtime.start_background("job".into(), TtsSelection::Default),
            Err(TtsWorkerError::Capacity)
        ));
        assert!(runtime.start("voice".into()).is_ok());
    }
}

struct ShortTts;
impl TtsProvider for ShortTts {
    fn adapter(&self) -> &'static str {
        "short"
    }
    fn open_worker(
        &self,
    ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
        Ok(crate::providers::tts::test_support::worker(
            move |_request, _original, _cancelled, on_pcm| {
                on_pcm(PcmF32Mono::new(vec![0.25; 96], 48_000))
            },
        ))
    }
}

async fn wait_for_finished(runtime: &TtsWorkerRuntime, lease: TtsLease) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        match runtime.poll(lease).expect("active TTS lease") {
            Some(TtsWorkerEvent::Finished) => return,
            Some(TtsWorkerEvent::Pcm(_)) | None => tokio::task::yield_now().await,
            Some(event) => panic!("unexpected TTS event: {event:?}"),
        }
    }
    panic!("TTS segment did not finish before the test deadline");
}

#[tokio::test]
async fn tts_stream_keeps_one_voice_permit_across_segments_and_competing_streams() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ShortTts),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    let stream_a = runtime.begin_stream();

    let segment_a1 = runtime
        .start_in_stream(stream_a, "first segment".into())
        .expect("first segment starts");
    wait_for_finished(&runtime, segment_a1).await;
    assert_eq!(runtime.admission.active_work(), 1);

    let stream_b = runtime.begin_stream();
    assert!(matches!(
        runtime.start_in_stream(stream_b, "competing session".into()),
        Err(TtsWorkerError::Capacity)
    ));
    assert_eq!(runtime.admission.active_work(), 1);

    let segment_a2 = runtime
        .start_in_stream(stream_a, "second segment".into())
        .expect("later segment reuses its stream's worker and permit");
    wait_for_finished(&runtime, segment_a2).await;
    assert_eq!(runtime.admission.active_work(), 1);

    runtime.close_stream(stream_a);
    assert_eq!(runtime.admission.active_work(), 0);
    runtime.close_stream(stream_b);
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test]
async fn a_second_stream_does_not_take_the_worker_of_a_stream_between_segments() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ShortTts),
        WorkerRuntimeConfig {
            max_workers: 2,
            voice_reserved_capacity: 2,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    let stream_a = runtime.begin_stream();
    let first_a = runtime.start_in_stream(stream_a, "a one".into()).unwrap();
    wait_for_finished(&runtime, first_a).await;

    let stream_b = runtime.begin_stream();
    let first_b = runtime.start_in_stream(stream_b, "b one".into()).unwrap();
    let second_a = runtime
        .start_in_stream(stream_a, "a two".into())
        .expect("the worker pinned to A stays available to A");
    wait_for_finished(&runtime, second_a).await;
    wait_for_finished(&runtime, first_b).await;
}

#[tokio::test]
async fn later_segment_starts_while_another_stream_waits_for_admission() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ShortTts),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    let stream_a = runtime.begin_stream();
    let first = runtime
        .start_in_stream(stream_a, "first segment".into())
        .expect("first stream segment starts");
    wait_for_finished(&runtime, first).await;

    let now = std::time::Instant::now();
    let stream_b = runtime.begin_stream();
    let mut waiting_b = match runtime.start_in_stream_or_wait(
        stream_b,
        "competing first segment".into(),
        now,
        now + Duration::from_secs(1),
    ) {
        TtsStreamStart::Waiting(wait) => wait,
        _ => panic!("competing stream should wait for voice capacity"),
    };
    assert!(matches!(
        waiting_b.poll(now + Duration::from_millis(1)),
        TtsStreamStartPoll::Pending
    ));

    let second = match runtime.start_in_stream_or_wait(
        stream_a,
        "later segment on bound stream".into(),
        now + Duration::from_millis(2),
        now + Duration::from_secs(1),
    ) {
        TtsStreamStart::Started(lease) => lease,
        _ => panic!("bound stream must bypass admission while another stream waits"),
    };
    wait_for_finished(&runtime, second).await;
    assert!(matches!(
        waiting_b.poll(now + Duration::from_millis(3)),
        TtsStreamStartPoll::Pending
    ));

    runtime.close_stream(stream_a);
    let b = match waiting_b.poll(now + Duration::from_millis(4)) {
        TtsStreamStartPoll::Started(lease) => lease,
        _ => panic!("waiting stream should start after the bound stream closes"),
    };
    wait_for_finished(&runtime, b).await;
    runtime.close_stream(stream_b);
    assert_eq!(runtime.admission.active_work(), 0);
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test]
async fn closing_tts_stream_during_segment_keeps_permit_until_segment_finishes() {
    let (runtime, chunks, emitted) = fixture();
    let stream = runtime.begin_stream();
    let lease = runtime
        .start_in_stream(stream, "still running".into())
        .expect("first stream segment starts");
    emit(&chunks, &emitted, 96);

    runtime.close_stream(stream);
    assert_eq!(runtime.admission.active_work(), 1);

    drop(chunks);
    wait_for_finished(&runtime, lease).await;
    assert_eq!(runtime.admission.active_work(), 0);
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test]
async fn bound_stream_segment_errors_are_start_failures_not_capacity_refusals() {
    let (runtime, chunks, emitted) = fixture();
    let stream = runtime.begin_stream();
    let lease = runtime
        .start_in_stream(stream, "still running".into())
        .expect("first stream segment starts");
    emit(&chunks, &emitted, 96);
    let now = std::time::Instant::now();

    // W7: the bound worker is busy, but the stream already owns its Provider Capacity.
    assert!(matches!(
        runtime.start_in_stream_or_wait(
            stream,
            "overlapping segment".into(),
            now,
            now + Duration::from_secs(1),
        ),
        TtsStreamStart::Failed
    ));
    let unknown = TtsStreamId(u64::MAX);
    assert!(matches!(
        runtime.start_in_stream_or_wait(unknown, "x".into(), now, now + Duration::from_secs(1)),
        TtsStreamStart::Failed
    ));

    drop(chunks);
    wait_for_finished(&runtime, lease).await;
    runtime.close_stream(stream);
    assert_eq!(runtime.admission.active_work(), 0);
}

#[test]
fn first_tts_segment_wait_starts_after_capacity_is_released_before_deadline() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(FailingTts(|| TtsError::RemoteTask, false)),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid TTS runtime");
    let stream = runtime.begin_stream();
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let mut wait = match runtime.start_in_stream_or_wait(
        stream,
        "first segment".into(),
        now,
        now + Duration::from_secs(1),
    ) {
        TtsStreamStart::Waiting(wait) => wait,
        _ => panic!("occupied TTS capacity should create a wait"),
    };

    assert!(matches!(
        wait.poll(now + Duration::from_millis(100)),
        TtsStreamStartPoll::Pending
    ));
    drop(held);
    let lease = match wait.poll(now + Duration::from_millis(200)) {
        TtsStreamStartPoll::Started(lease) => lease,
        _ => panic!("released TTS capacity should start the first segment"),
    };
    assert_eq!(runtime.admission.active_work(), 1);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "TTS worker did not terminate"
        );
        if matches!(runtime.poll(lease), Ok(Some(TtsWorkerEvent::Failed(_)))) {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(
        runtime.admission.active_work(),
        1,
        "stream still owns its permit"
    );
    let second = match runtime.start_in_stream_or_wait(
        stream,
        "second segment".into(),
        now + Duration::from_millis(250),
        now + Duration::from_secs(1),
    ) {
        TtsStreamStart::Started(lease) => lease,
        _ => panic!("later stream segments reuse the existing permit"),
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "second TTS segment did not terminate"
        );
        if matches!(runtime.poll(second), Ok(Some(TtsWorkerEvent::Failed(_)))) {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(runtime.admission.active_work(), 1);
    runtime.close_stream(stream);
    assert_eq!(runtime.admission.active_work(), 0);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn first_tts_segment_wait_refuses_at_deadline_without_starting() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(FailingTts(|| TtsError::RemoteTask, false)),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid TTS runtime");
    let stream = runtime.begin_stream();
    let held = runtime
        .admission
        .try_admit(crate::workers::ProviderWorkloadClass::Voice)
        .unwrap();
    let now = std::time::Instant::now();
    let deadline = now + Duration::from_secs(1);
    let mut wait = match runtime.start_in_stream_or_wait(
        stream,
        "expired first segment".into(),
        now,
        deadline,
    ) {
        TtsStreamStart::Waiting(wait) => wait,
        _ => panic!("occupied TTS capacity should create a wait"),
    };

    assert!(matches!(wait.poll(deadline), TtsStreamStartPoll::Refused));
    assert_eq!(runtime.admission.active_work(), 1);
    drop(held);
    assert_eq!(runtime.admission.active_work(), 0);
    runtime.close_stream(stream);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn background_reset_receipt_tracks_its_worker_not_the_entire_pool() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ShortTts),
        WorkerRuntimeConfig {
            max_workers: 2,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    assert!(runtime.has_background_capacity());
    for _ in 0..2 {
        let lease = runtime
            .start_background("one shot".into(), TtsSelection::Default)
            .unwrap();
        let reset = runtime.reset_receipt(lease);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut completed = false;
        while std::time::Instant::now() < deadline {
            match runtime.poll(lease).unwrap() {
                Some(TtsWorkerEvent::Finished) => {
                    completed = true;
                    break;
                }
                Some(
                    TtsWorkerEvent::Failed(_)
                    | TtsWorkerEvent::Cancelled
                    | TtsWorkerEvent::CleanupTimedOut,
                ) => {
                    panic!("Unexpected native terminal");
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        assert!(completed);
        while reset.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!reset.load(Ordering::Acquire));
        assert!(!runtime.has_lease(lease));
        assert_eq!(runtime.active_leases(), 0);
    }
}

#[tokio::test]
async fn tts_default_selection_and_pinned_voice_reach_the_same_worker_interface() {
    use crate::{
        providers::{TtsSelection, TtsWorker, tts::test_support},
        services::provider_diagnostic::ProviderDiagnosticOperation,
    };

    struct RecordingSelection(Arc<Mutex<Vec<TtsSelection>>>);
    impl TtsProvider for RecordingSelection {
        fn adapter(&self) -> &'static str {
            "selection-recorder"
        }
        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            let seen = self.0.clone();
            Ok(test_support::worker(move |request, _, _, on_pcm| {
                seen.lock().unwrap().push(request.selection.clone());
                on_pcm(PcmF32Mono::new(vec![0.1; 96], 48_000))
            }))
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::new(RecordingSelection(seen.clone())),
            WorkerRuntimeConfig::default(),
        )
        .expect("valid test worker runtime configuration"),
    );
    let lease = runtime.start("Voice session".into()).unwrap();
    loop {
        match runtime.poll(lease).unwrap() {
            Some(TtsWorkerEvent::Finished) => break,
            Some(TtsWorkerEvent::Pcm(_)) | None => tokio::task::yield_now().await,
            event => panic!("unexpected worker event: {event:?}"),
        }
    }
    while runtime.reset_pending() {
        tokio::task::yield_now().await;
    }
    let request = TtsDiagnosticRequest {
        text: "Diagnostic".into(),
        voice: None,
        language: None,
    };
    let mut diagnostic = runtime.diagnostic(request.clone());
    diagnostic
        .execute(tokio_util::sync::CancellationToken::new())
        .await
        .unwrap();
    assert!(diagnostic.await_terminal_acknowledgement().await);

    let pinned = TtsSelection::Voice {
        voice: "maichi".into(),
        language: "vi-VN".into(),
    };
    let view = Arc::new(runtime.logical_view_for_test(pinned.clone()));
    let mut diagnostic = view.diagnostic(request);
    diagnostic
        .execute(tokio_util::sync::CancellationToken::new())
        .await
        .unwrap();
    assert!(diagnostic.await_terminal_acknowledgement().await);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![TtsSelection::Default, TtsSelection::Default, pinned]
    );
    assert!(runtime.shutdown_acknowledged());
}

struct DiagnosticSelectionTts {
    adapter: &'static str,
    seen: Arc<Mutex<Vec<TtsDiagnosticRequest>>>,
}

#[test]
fn adapter_registration_diagnostic_rules_declare_exceptions() {
    let registry = crate::providers::compiled_provider_adapter_registry();

    assert_eq!(
        registry
            .tts("edge_tts")
            .expect("Edge TTS has diagnostic rules")
            .diagnostic_language("en-US-AriaNeural"),
        Some("en-US")
    );
    assert!(
        registry
            .tts("zerotts_onnx")
            .expect("ZeroTTS has diagnostic rules")
            .validates_effective_selection()
    );
    assert!(
        !registry
            .tts("chillaudio_ws")
            .expect("ChillAudio has diagnostic rules")
            .validates_effective_selection()
    );
}

impl TtsProvider for DiagnosticSelectionTts {
    fn adapter(&self) -> &'static str {
        self.adapter
    }

    fn open_worker(&self) -> Result<Box<dyn crate::providers::TtsWorker>, TtsError> {
        Ok(crate::providers::tts::test_support::worker(
            |_request, _original, _cancelled, _on_pcm| Ok(()),
        ))
    }

    fn validate_diagnostic(&self, request: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        self.seen.lock().unwrap().push(request.clone());
        Ok(())
    }
}

fn diagnostic_selection_runtime(
    adapter: &'static str,
    binding: TtsSelection,
) -> (TtsWorkerRuntime, Arc<Mutex<Vec<TtsDiagnosticRequest>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let runtime = TtsWorkerRuntime::retained_with_binding(
        Arc::new(DiagnosticSelectionTts {
            adapter,
            seen: Arc::clone(&seen),
        }),
        WorkerRuntimeConfig::default(),
        binding,
    )
    .expect("valid test worker runtime configuration");
    (runtime, seen)
}

#[test]
fn adapter_registration_diagnostic_edge_infers_language_from_voice_when_omitted() {
    let (runtime, seen) = diagnostic_selection_runtime("edge_tts", TtsSelection::Default);
    let request = TtsDiagnosticRequest {
        text: "hello".into(),
        voice: Some("en-US-AriaNeural".into()),
        language: None,
    };

    let effective = runtime
        .effective_diagnostic_request(request.clone())
        .unwrap();

    assert_eq!(
        effective.selection,
        TtsSelection::Voice {
            voice: "en-US-AriaNeural".into(),
            language: "en-US".into(),
        }
    );
    assert_eq!(*seen.lock().unwrap(), vec![request]);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn adapter_registration_diagnostic_edge_preserves_explicit_language() {
    let (runtime, seen) = diagnostic_selection_runtime("edge_tts", TtsSelection::Default);
    let request = TtsDiagnosticRequest {
        text: "hello".into(),
        voice: Some("vi-VN-HoaiMyNeural".into()),
        language: Some("en-US".into()),
    };

    let effective = runtime
        .effective_diagnostic_request(request.clone())
        .unwrap();

    assert_eq!(
        effective.selection,
        TtsSelection::Voice {
            voice: "vi-VN-HoaiMyNeural".into(),
            language: "en-US".into(),
        }
    );
    assert_eq!(*seen.lock().unwrap(), vec![request]);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn adapter_registration_diagnostic_zerotts_validates_effective_bound_selection() {
    let binding = TtsSelection::Voice {
        voice: "maichi".into(),
        language: "vi-VN".into(),
    };
    let (runtime, seen) = diagnostic_selection_runtime("zerotts_onnx", binding.clone());
    let request = TtsDiagnosticRequest {
        text: "hello".into(),
        voice: None,
        language: None,
    };

    let effective = runtime.effective_diagnostic_request(request).unwrap();

    assert_eq!(effective.selection, binding);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![TtsDiagnosticRequest {
            text: "hello".into(),
            voice: Some("maichi".into()),
            language: Some("vi-VN".into()),
        }]
    );
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn adapter_registration_diagnostic_other_registered_tts_adapters_validate_raw_request() {
    let binding = TtsSelection::Voice {
        voice: "hoai_my".into(),
        language: "vi-VN".into(),
    };
    let (runtime, seen) = diagnostic_selection_runtime("chillaudio_ws", binding.clone());
    let request = TtsDiagnosticRequest {
        text: "hello".into(),
        voice: None,
        language: None,
    };

    let effective = runtime
        .effective_diagnostic_request(request.clone())
        .unwrap();

    assert_eq!(effective.selection, binding);
    assert_eq!(*seen.lock().unwrap(), vec![request]);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn adapter_registration_diagnostic_without_rules_uses_raw_request_validation() {
    let (runtime, seen) = diagnostic_selection_runtime(
        "test_only_unknown_tts",
        TtsSelection::Voice {
            voice: "configured".into(),
            language: "en-US".into(),
        },
    );
    let request = TtsDiagnosticRequest {
        text: "hello".into(),
        voice: None,
        language: None,
    };

    let effective = runtime
        .effective_diagnostic_request(request.clone())
        .unwrap();

    assert_eq!(
        effective.selection,
        TtsSelection::Voice {
            voice: "configured".into(),
            language: "en-US".into(),
        }
    );
    assert_eq!(*seen.lock().unwrap(), vec![request]);
    assert!(runtime.shutdown_acknowledged());
}

/// Opens a worker only once every other worker of the pool is opening too, so a pool that
/// opened workers one after another fails instead of hanging.
struct RendezvousTts {
    pool: usize,
    opened: Arc<std::sync::atomic::AtomicUsize>,
    dropped: Arc<std::sync::atomic::AtomicUsize>,
    fail_index: Option<usize>,
}
struct RendezvousWorker(Arc<std::sync::atomic::AtomicUsize>);
impl Drop for RendezvousWorker {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}
impl TtsProvider for RendezvousTts {
    fn adapter(&self) -> &'static str {
        "rendezvous"
    }
    fn open_worker(&self) -> Result<Box<dyn crate::providers::TtsWorker>, TtsError> {
        let index = self.opened.fetch_add(1, Ordering::AcqRel);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while self.opened.load(Ordering::Acquire) < self.pool {
            if std::time::Instant::now() > deadline {
                return Err(TtsError::Failed);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if self.fail_index == Some(index) {
            return Err(TtsError::Failed);
        }
        Ok(Box::new(RendezvousWorker(Arc::clone(&self.dropped))))
    }
}
impl crate::providers::TtsWorker for RendezvousWorker {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        Ok(())
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

fn rendezvous_pool(
    fail_index: Option<usize>,
) -> (
    Result<TtsWorkerRuntime, TtsWorkerError>,
    Arc<std::sync::atomic::AtomicUsize>,
) {
    let dropped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider = RendezvousTts {
        pool: 4,
        opened: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        dropped: Arc::clone(&dropped),
        fail_index,
    };
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(provider),
        WorkerRuntimeConfig {
            max_workers: 4,
            ..WorkerRuntimeConfig::default()
        },
    );
    (runtime, dropped)
}

#[test]
fn retained_pool_opens_every_worker_at_the_same_time() {
    let (runtime, _) = rendezvous_pool(None);

    assert!(runtime.is_ok());
}

#[test]
fn one_failed_worker_fails_the_pool_and_joins_every_other_worker() {
    let (runtime, dropped) = rendezvous_pool(Some(1));

    assert!(matches!(runtime, Err(TtsWorkerError::Initialization)));
    // The three healthy workers released their native state before construction returned.
    assert_eq!(dropped.load(Ordering::Acquire), 3);
}

fn fixture_with_grace(
    cleanup_grace: Duration,
) -> (TtsWorkerRuntime, mpsc::Sender<usize>, mpsc::Receiver<()>) {
    let (chunks_tx, chunks_rx) = mpsc::channel();
    let (emitted_tx, emitted_rx) = mpsc::channel();
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(ControlledTts {
            chunks: Arc::new(Mutex::new(chunks_rx)),
            emitted: emitted_tx,
        }),
        WorkerRuntimeConfig {
            max_workers: 1,
            final_timeout: Duration::from_secs(15),
            cleanup_grace,
            ..WorkerRuntimeConfig::default()
        },
    )
    .expect("valid test worker runtime configuration");
    (runtime, chunks_tx, emitted_rx)
}

/// Waits in real time for a background reclaim; the native worker acknowledges on its own thread.
fn wait_for_no_leases(runtime: &TtsWorkerRuntime) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if runtime.active_leases() == 0 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn detached_cancel_reclaims_slot_when_worker_acknowledges_after_grace() {
    let (runtime, chunks, emitted) = fixture_with_grace(Duration::from_millis(30));
    let lease = runtime.start("fixture".into()).unwrap();
    // Cancel only once the worker is inside native synthesis, as a barge-in would.
    emit(&chunks, &emitted, 96);
    runtime.cancel_and_detach(lease).unwrap();
    // The native worker is still busy past cleanup grace, so the slot is quarantined.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(runtime.active_leases(), 1);
    // The worker finally observes cancellation and returns its terminal event.
    chunks.send(1).unwrap();
    assert!(
        wait_for_no_leases(&runtime),
        "a late terminal acknowledgement must release the quarantined slot"
    );
    // The acknowledged worker is usable again, and the pool can unload.
    let next = runtime.start("again".into()).unwrap();
    emit(&chunks, &emitted, 96);
    runtime.cancel_and_detach(next).unwrap();
    chunks.send(1).unwrap();
    assert!(wait_for_no_leases(&runtime));
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test(start_paused = true)]
async fn polled_cleanup_timeout_reclaims_slot_when_worker_acknowledges_late() {
    let (runtime, chunks, emitted) = fixture();
    let lease = runtime.start("fixture".into()).unwrap();
    emit(&chunks, &emitted, 96);
    runtime.cancel(lease).unwrap();
    tokio::time::advance(Duration::from_secs(5)).await;
    assert!(matches!(
        runtime.poll(lease).unwrap(),
        Some(TtsWorkerEvent::CleanupTimedOut)
    ));
    assert_eq!(runtime.active_leases(), 1);
    chunks.send(1).unwrap();
    assert!(
        wait_for_no_leases(&runtime),
        "a late terminal acknowledgement must release the quarantined slot"
    );
    assert!(runtime.shutdown_acknowledged());
}

#[tokio::test]
async fn unload_ready_reports_open_streams_without_closing_the_pool() {
    let (runtime, chunks, emitted) = fixture_with_grace(Duration::from_secs(5));
    assert!(runtime.unload_ready());
    let stream = runtime.begin_stream();
    assert!(!runtime.unload_ready(), "an open stream blocks unload");
    // Asking did not close the pool: the stream can still synthesize.
    let lease = runtime.start_in_stream(stream, "fixture".into()).unwrap();
    emit(&chunks, &emitted, 96);
    drop(chunks);
    wait_for_finished(&runtime, lease).await;
    assert_eq!(runtime.active_leases(), 0);
    assert!(!runtime.unload_ready(), "the stream is still open");
    runtime.close_stream(stream);
    assert!(runtime.unload_ready());
    assert!(runtime.shutdown_acknowledged());
}

/// Panics on the text "panic", or on the first reset when `on_reset` is set.
#[derive(Clone)]
struct PanickingTts {
    on_reset: bool,
}
impl TtsProvider for PanickingTts {
    fn adapter(&self) -> &'static str {
        "panicking"
    }
    fn open_worker(&self) -> Result<Box<dyn crate::providers::TtsWorker>, TtsError> {
        Ok(Box::new(self.clone()))
    }
    fn validate_diagnostic(&self, _: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        Ok(())
    }
}
impl crate::providers::TtsWorker for PanickingTts {
    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        assert_ne!(request.text, "panic", "fake native panic");
        Ok(())
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        assert!(!self.on_reset, "fake native reset panic");
        Ok(())
    }
}

async fn next_terminal(runtime: &TtsWorkerRuntime, lease: TtsLease) -> TtsWorkerEvent {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match runtime.poll(lease).unwrap() {
                Some(event) => return event,
                None => tokio::time::sleep(Duration::from_millis(1)).await,
            }
        }
    })
    .await
    .expect("terminal TTS event")
}

#[tokio::test]
async fn a_panicked_worker_leaves_the_pool_usable_and_unloadable() {
    for on_reset in [false, true] {
        let runtime = TtsWorkerRuntime::retained(
            Arc::new(PanickingTts { on_reset }),
            WorkerRuntimeConfig {
                max_workers: 2,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .unwrap();
        let text = if on_reset { "hello" } else { "panic" };
        let lease = runtime.start(text.into()).unwrap();
        let event = next_terminal(&runtime, lease).await;
        assert_eq!(matches!(event, TtsWorkerEvent::Finished), on_reset);
        assert_eq!(matches!(event, TtsWorkerEvent::Failed(_)), !on_reset);
        tokio::time::timeout(Duration::from_secs(2), runtime.wait_pilot_work_idle())
            .await
            .expect("the panicked worker acknowledges its reset");
        let healthy = |flags: Vec<Arc<AtomicBool>>| {
            flags
                .iter()
                .filter(|flag| flag.load(Ordering::Acquire))
                .count()
        };
        assert_eq!(healthy(runtime.health_flags()), 1);

        let lease = runtime.start("hello".into()).unwrap();
        assert!(matches!(
            next_terminal(&runtime, lease).await,
            TtsWorkerEvent::Finished
        ));
        runtime.wait_pilot_work_idle().await;
        assert!(runtime.shutdown_acknowledged());
    }
}

/// Panics while synthesizing, and again when the retired worker is destroyed.
struct DropPanickingTts;
impl TtsProvider for DropPanickingTts {
    fn adapter(&self) -> &'static str {
        "drop-panicking"
    }
    fn open_worker(&self) -> Result<Box<dyn crate::providers::TtsWorker>, TtsError> {
        Ok(Box::new(DropPanickingWorker))
    }
    fn validate_diagnostic(&self, _: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        Ok(())
    }
}
struct DropPanickingWorker;
impl Drop for DropPanickingWorker {
    fn drop(&mut self) {
        panic!("fake native destructor panic");
    }
}
impl crate::providers::TtsWorker for DropPanickingWorker {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        panic!("fake native panic")
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[tokio::test]
async fn a_panicking_destructor_neither_blocks_the_pool_nor_acknowledges_shutdown() {
    let runtime = TtsWorkerRuntime::retained(
        Arc::new(DropPanickingTts),
        WorkerRuntimeConfig {
            max_workers: 1,
            voice_reserved_capacity: 1,
            ..WorkerRuntimeConfig::default()
        },
    )
    .unwrap();
    let lease = runtime.start("hello".into()).unwrap();
    assert!(matches!(
        next_terminal(&runtime, lease).await,
        TtsWorkerEvent::Failed(_)
    ));
    tokio::time::timeout(Duration::from_secs(2), runtime.wait_pilot_work_idle())
        .await
        .expect("the retired worker acknowledges its reset");
    assert!(!runtime.shutdown_acknowledged());
}
