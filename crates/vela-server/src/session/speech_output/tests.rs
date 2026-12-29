use super::{SentenceSegmenter, sanitize_tts_text};
use crate::config::SpeechOutputConfig;

#[test]
fn waiting_tts_segment_is_not_announced_again_and_cancel_drops_the_wait() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        workers::{TtsWorkerEvent, TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::{Duration, Instant},
    };

    struct FailingTts;
    impl TtsProvider for FailingTts {
        fn adapter(&self) -> &'static str {
            "admission-wait-failing"
        }

        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(FailingTtsWorker))
        }
    }
    struct FailingTtsWorker;
    impl TtsWorker for FailingTtsWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            _: &mut dyn FnMut(crate::audio::PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            Err(TtsError::RemoteTask)
        }

        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let provider: Arc<dyn TtsProvider> = Arc::new(FailingTts);
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test TTS runtime"),
    );
    let held_stream = runtime.begin_stream();
    let held_lease = runtime
        .start_in_stream(held_stream, "occupy capacity".into())
        .expect("first stream starts");
    let mut output = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    output.set_voice_admission_wait(Some(Duration::from_secs(1)));
    output.push_delta("Waiting sentence.").unwrap();
    output.finish_input().unwrap();

    let now = Instant::now();
    assert!(matches!(
        output.poll_at(now).unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(
        output
            .poll_at(now + Duration::from_millis(1))
            .unwrap()
            .is_none()
    );
    assert!(
        output
            .poll_at(now + Duration::from_millis(2))
            .unwrap()
            .is_none()
    );
    assert!(
        output
            .pending
            .front()
            .expect("waiting segment stays pending")
            .announced
    );

    output.cancel();
    output.release();
    let next_stream = runtime.begin_stream();
    let mut next_wait = match runtime.start_in_stream_or_wait(
        next_stream,
        "next waiter".into(),
        now + Duration::from_millis(3),
        now + Duration::from_secs(1),
    ) {
        crate::workers::TtsStreamStart::Waiting(wait) => wait,
        _ => panic!("held capacity should create the next wait"),
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        assert!(Instant::now() < deadline, "held worker did not terminate");
        if matches!(
            runtime.poll(held_lease),
            Ok(Some(TtsWorkerEvent::Failed(_)))
        ) {
            break;
        }
        std::thread::yield_now();
    }
    runtime.close_stream(held_stream);
    let next_lease = match next_wait.poll(now + Duration::from_millis(200)) {
        crate::workers::TtsStreamStartPoll::Started(lease) => lease,
        _ => panic!("cancelled waiter must release FIFO position immediately"),
    };
    loop {
        assert!(
            Instant::now() < deadline,
            "next waiter worker did not terminate"
        );
        if matches!(
            runtime.poll(next_lease),
            Ok(Some(TtsWorkerEvent::Failed(_)))
        ) {
            break;
        }
        std::thread::yield_now();
    }
    runtime.close_stream(next_stream);
    assert_eq!(runtime.active_work(), 0);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn waiting_first_segment_is_started_after_capacity_release_and_produces_audio() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{
        audio::PcmF32Mono,
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        workers::{TtsWorkerEvent, TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::{Duration, Instant},
    };

    struct PcmTts;
    impl TtsProvider for PcmTts {
        fn adapter(&self) -> &'static str {
            "admission-wait-pcm"
        }

        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(PcmWorker))
        }
    }
    struct PcmWorker;
    impl TtsWorker for PcmWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            on_pcm(PcmF32Mono::new(vec![0.1; 14_400], 48_000))
        }

        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let provider: Arc<dyn TtsProvider> = Arc::new(PcmTts);
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test TTS runtime"),
    );
    let held_stream = runtime.begin_stream();
    let held_lease = runtime
        .start_in_stream(held_stream, "holds the stream permit".into())
        .expect("first stream starts");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        assert!(
            Instant::now() < deadline,
            "holder TTS segment did not terminate"
        );
        if matches!(runtime.poll(held_lease), Ok(Some(TtsWorkerEvent::Finished))) {
            break;
        }
        std::thread::yield_now();
    }

    let mut output = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    output.set_voice_admission_wait(Some(Duration::from_secs(1)));
    output.push_delta("Waiting answer.").unwrap();
    output.finish_input().unwrap();
    let now = Instant::now();
    assert!(matches!(
        output.poll_at(now).unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(
        output
            .poll_at(now + Duration::from_millis(1))
            .unwrap()
            .is_none()
    );
    assert!(
        output
            .poll_at(now + Duration::from_millis(2))
            .unwrap()
            .is_none()
    );

    runtime.close_stream(held_stream);
    let mut started = false;
    let mut audio_packets = 0;
    let deadline = Instant::now() + Duration::from_secs(2);
    while audio_packets == 0 {
        assert!(
            Instant::now() < deadline,
            "admitted TTS wait did not produce audio"
        );
        match output
            .poll_at(now + Duration::from_millis(200))
            .expect("admitted first segment synthesizes")
        {
            Some(SpeechOutputEvent::Started) => started = true,
            Some(SpeechOutputEvent::AudioPacket(_)) => audio_packets += 1,
            Some(SpeechOutputEvent::SegmentReady { .. }) => {
                panic!("waiting segment was announced more than once")
            }
            Some(SpeechOutputEvent::Drained) | None => {}
        }
        std::thread::yield_now();
    }
    assert!(started, "TTS start follows playable audio readiness");
    output.cancel();
    output.release();
    assert_eq!(runtime.active_work(), 0);
    assert!(runtime.shutdown_acknowledged());
}

#[test]
fn only_capacity_refusals_are_reported_as_admission_refused() {
    use super::{SpeechOutput, SpeechOutputError, SpeechOutputEvent};
    use crate::{
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        session::metrics::{VoiceAdmissionEvent, VoiceAdmissionOutcome},
        workers::{TtsWorkerEvent, TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::Instant,
    };

    struct SilentTts;
    impl TtsProvider for SilentTts {
        fn adapter(&self) -> &'static str {
            "admission-refusal-classification"
        }

        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(SilentWorker))
        }
    }
    struct SilentWorker;
    impl TtsWorker for SilentWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            _: &mut dyn FnMut(crate::audio::PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            Ok(())
        }

        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let provider: Arc<dyn TtsProvider> = Arc::new(SilentTts);
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test TTS runtime"),
    );
    let start_segment = |output: &mut SpeechOutput| {
        output.push_delta("Spoken sentence.").unwrap();
        output.finish_input().unwrap();
        let now = Instant::now();
        assert!(matches!(
            output.poll_at(now),
            Ok(Some(SpeechOutputEvent::SegmentReady { .. }))
        ));
        output.poll_at(now)
    };

    // Fail-fast (W6) with exhausted capacity: an immediate Capacity Refusal.
    let held_stream = runtime.begin_stream();
    let held_lease = runtime
        .start_in_stream(held_stream, "holds the stream permit".into())
        .expect("first stream starts");
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while !matches!(runtime.poll(held_lease), Ok(Some(TtsWorkerEvent::Finished))) {
        assert!(
            Instant::now() < deadline,
            "holder TTS segment did not terminate"
        );
        std::thread::yield_now();
    }
    let mut refused = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    assert_eq!(
        start_segment(&mut refused).err(),
        Some(SpeechOutputError::Synthesis)
    );
    assert_eq!(
        refused.take_admission_events().collect::<Vec<_>>(),
        vec![VoiceAdmissionEvent::Finished {
            outcome: VoiceAdmissionOutcome::Refused,
            waited_ms: 0,
        }]
    );
    refused.release();

    // Refused while the round may still turn into a tool call: tried again once it is the answer.
    let mut held = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    let now = Instant::now();
    held.hold();
    held.push_delta("Xin chào bạn. ").unwrap();
    for _ in 0..3 {
        assert!(held.poll_at(now).unwrap().is_none());
    }
    assert_eq!(held.take_admission_events().count(), 1, "one attempt");
    runtime.close_stream(held_stream);
    held.release_hold();
    assert!(matches!(
        held.poll_at(now),
        Ok(Some(SpeechOutputEvent::SegmentReady { .. }))
    ));
    assert!(held.poll_at(now).is_ok());
    // The worker has nothing to say, so the poll that starts it may already see it finish.
    assert!(held.active_worker.is_some() || held.segments_finished == 1);
    held.cancel();
    held.release();
    // The cancelled worker is acknowledged on a thread of its own.
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while runtime.active_work() > 0 {
        assert!(Instant::now() < deadline, "cancelled worker still active");
        std::thread::yield_now();
    }

    // A stream the runtime no longer knows fails without a Capacity Refusal.
    let mut failed = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    runtime.close_stream(failed.tts_stream.expect("worker output owns a stream"));
    assert_eq!(
        start_segment(&mut failed).err(),
        Some(SpeechOutputError::Synthesis)
    );
    assert_eq!(failed.take_admission_events().count(), 0);
    failed.release();
    assert_eq!(runtime.active_work(), 0);
}

#[test]
fn short_streaming_segment_waits_for_completion_before_starting_playback() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{
        audio::PcmF32Mono,
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        workers::{TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
        time::Duration,
    };

    struct GatedProvider {
        emitted: mpsc::Sender<usize>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
    }
    struct GatedWorker {
        emitted: mpsc::Sender<usize>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
    }
    impl TtsProvider for GatedProvider {
        fn adapter(&self) -> &'static str {
            "gated"
        }
        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(GatedWorker {
                emitted: self.emitted.clone(),
                release: Arc::clone(&self.release),
            }))
        }
    }
    impl TtsWorker for GatedWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            for frame in 1..=5 {
                on_pcm(PcmF32Mono::new(vec![0.1; 2_880], 48_000))?;
                self.emitted.send(frame).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
            Ok(())
        }
        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let (emitted_tx, emitted_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let provider: Arc<dyn TtsProvider> = Arc::new(GatedProvider {
        emitted: emitted_tx,
        release: Arc::new(Mutex::new(release_rx)),
    });
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                command_capacity: 4,
                final_timeout: Duration::from_secs(2),
                cleanup_grace: Duration::from_secs(1),
            },
        )
        .expect("valid test worker runtime configuration"),
    );
    let mut output =
        SpeechOutput::with_worker(provider, runtime, SpeechOutputConfig::default()).unwrap();
    output
        .push_delta("Một câu có âm thanh phát từng phần. ")
        .unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(output.poll().unwrap().is_none());
    for expected in 1..=5 {
        if expected > 1 {
            release_tx.send(()).unwrap();
        }
        assert_eq!(
            emitted_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            expected
        );
        for _ in 0..10_000 {
            let event = output.poll().unwrap();
            if output.packets.len() == expected {
                assert!(event.is_none(), "Started while worker still has more PCM");
                break;
            }
            assert!(
                event.is_none(),
                "Started before packet {expected} reached the queue"
            );
            std::thread::yield_now();
        }
        assert_eq!(output.packets.len(), expected);
        assert!(
            output.poll().unwrap().is_none(),
            "Started with worker active at packet {expected}"
        );
    }
    release_tx.send(()).unwrap();
    let mut started = false;
    for _ in 0..10_000 {
        if matches!(output.poll().unwrap(), Some(SpeechOutputEvent::Started)) {
            started = true;
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        started,
        "short segment did not start after worker completion"
    );
    for _ in 0..5 {
        assert!(matches!(
            output.poll().unwrap(),
            Some(SpeechOutputEvent::AudioPacket(_))
        ));
    }
}

#[test]
fn long_streaming_segment_starts_at_bounded_initial_buffer() {
    use super::{MAX_BUFFERED_PACKETS, SpeechOutput, SpeechOutputEvent};
    use crate::{
        audio::PcmF32Mono,
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        workers::{TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
        time::Duration,
    };

    struct LargeChunkProvider(Arc<Mutex<mpsc::Receiver<()>>>);
    struct LargeChunkWorker(Arc<Mutex<mpsc::Receiver<()>>>);
    impl TtsProvider for LargeChunkProvider {
        fn adapter(&self) -> &'static str {
            "large-chunk"
        }
        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(LargeChunkWorker(Arc::clone(&self.0))))
        }
    }
    impl TtsWorker for LargeChunkWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            on_pcm(PcmF32Mono::new(
                vec![0.1; 2_880 * MAX_BUFFERED_PACKETS],
                48_000,
            ))?;
            self.0.lock().unwrap().recv().unwrap();
            Ok(())
        }
        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let (release_tx, release_rx) = mpsc::channel();
    let provider: Arc<dyn TtsProvider> =
        Arc::new(LargeChunkProvider(Arc::new(Mutex::new(release_rx))));
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                command_capacity: 4,
                final_timeout: Duration::from_secs(2),
                cleanup_grace: Duration::from_secs(1),
            },
        )
        .expect("valid test worker runtime configuration"),
    );
    let mut output =
        SpeechOutput::with_worker(provider, runtime, SpeechOutputConfig::default()).unwrap();
    output
        .push_delta("Một câu đủ dài để kiểm tra bộ đệm đầu lượt. ")
        .unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    let mut started = false;
    for _ in 0..10_000 {
        if matches!(output.poll().unwrap(), Some(SpeechOutputEvent::Started)) {
            started = true;
            break;
        }
        std::thread::yield_now();
    }
    assert!(
        started,
        "bounded long segment must start without waiting for worker completion"
    );
    assert!(output.active_worker.is_some());
    assert!(output.packets.len() >= MAX_BUFFERED_PACKETS);
    release_tx.send(()).unwrap();
}

#[tokio::test(start_paused = true)]
async fn slow_native_segments_finish_before_playback_without_losing_progress() {
    use super::{MAX_BUFFERED_PACKETS, SpeechOutput, SpeechOutputEvent};
    use crate::{
        audio::PcmF32Mono,
        providers::{TtsError, TtsProvider},
        workers::{TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, Mutex, mpsc},
        time::Duration,
    };
    struct ControlledTts {
        emitted: mpsc::Sender<()>,
        release: Arc<Mutex<mpsc::Receiver<usize>>>,
    }
    impl TtsProvider for ControlledTts {
        fn adapter(&self) -> &'static str {
            "controlled-native"
        }
        fn segment_prebuffer_limit(&self) -> Option<Duration> {
            Some(Duration::from_secs(21))
        }
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            let captured_emitted = self.emitted.clone();
            let captured_release = self.release.clone();
            Ok(crate::providers::tts::test_support::worker(
                move |_request, _original, _cancelled, on_pcm| {
                    loop {
                        let frames = captured_release
                            .lock()
                            .unwrap()
                            .recv()
                            .map_err(|_| TtsError::Failed)?;
                        if frames == 0 {
                            return Ok(());
                        }
                        on_pcm(PcmF32Mono::new(vec![0.1; 2_880 * frames], 48_000))?;
                        captured_emitted.send(()).map_err(|_| TtsError::Failed)?;
                    }
                },
            ))
        }
    }
    let (emitted_tx, emitted_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let provider: Arc<dyn TtsProvider> = Arc::new(ControlledTts {
        emitted: emitted_tx,
        release: Arc::new(Mutex::new(release_rx)),
    });
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                final_timeout: Duration::from_secs(15),
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test worker runtime configuration"),
    );
    let mut output =
        SpeechOutput::with_worker(provider, runtime, SpeechOutputConfig::default()).unwrap();
    output
        .push_delta("Rust là một ngôn ngữ lập trình hệ thống.")
        .unwrap();
    output.finish_input().unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    output.poll().unwrap();
    for frames in [MAX_BUFFERED_PACKETS, 10, 10] {
        tokio::time::advance(Duration::from_secs(6)).await;
        release_tx.send(frames).unwrap();
        emitted_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            output.poll().unwrap().is_none(),
            "segment started before all its audio existed"
        );
    }
    release_tx.send(0).unwrap();
    let mut started = false;
    for _ in 0..10_000 {
        if matches!(output.poll().unwrap(), Some(SpeechOutputEvent::Started)) {
            started = true;
            break;
        }
        std::thread::yield_now();
    }
    assert!(started);
    assert_eq!(output.packets.len(), MAX_BUFFERED_PACKETS + 20);
    output.cancel();
    assert!(output.packets.is_empty());
}

#[test]
fn staged_audio_is_bounded_and_cancellation_discards_it() {
    use super::{SpeechOutput, SpeechOutputError};
    use crate::{audio::PcmF32Mono, providers::TtsProvider};
    use std::{sync::Arc, time::Duration};
    struct BufferedTts;
    impl TtsProvider for BufferedTts {
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            Ok(crate::providers::tts::test_support::worker(|_, _, _, _| {
                Err(crate::providers::TtsError::Failed)
            }))
        }
        fn adapter(&self) -> &'static str {
            "buffered"
        }
        fn segment_prebuffer_limit(&self) -> Option<Duration> {
            Some(Duration::from_millis(60))
        }
    }
    let mut output =
        SpeechOutput::with_config(Arc::new(BufferedTts), SpeechOutputConfig::default()).unwrap();
    output
        .push_provider_pcm(PcmF32Mono::new(vec![0.1; 2_880], 48_000))
        .unwrap();
    assert!(output.packets.is_empty());
    assert_eq!(output.segment_packets.len(), 1);
    output.cancel();
    assert!(output.segment_packets.is_empty());
    assert_eq!(
        output.push_provider_pcm(PcmF32Mono::new(vec![0.1; 2_880 * 3], 48_000)),
        Err(SpeechOutputError::Backpressure)
    );
    assert!(output.packets.is_empty());
    assert!(output.segment_packets.is_empty());
}

#[test]
fn first_five_packets_are_sent_before_realtime_pacing() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{audio::PcmF32Mono, providers::TtsProvider};
    use std::sync::Arc;

    struct TenFrames;
    impl TtsProvider for TenFrames {
        fn adapter(&self) -> &'static str {
            "ten-frames"
        }
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            Ok(crate::providers::tts::test_support::worker(
                move |_request, _original, _cancelled, on_pcm| {
                    on_pcm(PcmF32Mono::new(vec![0.1; 2_880 * 10], 48_000))
                },
            ))
        }
    }
    let mut output =
        SpeechOutput::with_config(Arc::new(TenFrames), SpeechOutputConfig::default()).unwrap();
    output.push_delta("Một câu đủ dài.").unwrap();
    output.finish_input().unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    for packet in 1..=5 {
        assert!(
            matches!(
                output.poll().unwrap(),
                Some(SpeechOutputEvent::AudioPacket(_))
            ),
            "packet {packet} should prebuffer immediately"
        );
    }
    assert!(
        output.poll().unwrap().is_none(),
        "sixth packet must wait for pacing"
    );
    let origin = std::time::Instant::now() - std::time::Duration::from_millis(61);
    output.playback_origin = Some(origin);
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
    assert_eq!(
        output.packet_send_deadline(),
        Some(origin + std::time::Duration::from_millis(120)),
        "late polls must retain the absolute cadence"
    );
}

#[test]
fn paced_deadlines_are_anchored_to_first_packet_even_if_prebuffer_is_delayed() {
    use super::SpeechOutput;
    use crate::providers::tts::UnavailableTts;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let mut output =
        SpeechOutput::with_config(Arc::new(UnavailableTts), SpeechOutputConfig::default()).unwrap();
    let first_packet_at = Instant::now();
    output.playback_origin = Some(first_packet_at);
    output.packets_sent = 5;
    assert_eq!(
        output.packet_send_deadline(),
        Some(first_packet_at + Duration::from_millis(60))
    );
    output.packets_sent = 6;
    assert_eq!(
        output.packet_send_deadline(),
        Some(first_packet_at + Duration::from_millis(120))
    );
}

#[test]
fn pacing_reanchors_after_audio_starvation_instead_of_catching_up() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::providers::tts::UnavailableTts;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let mut output =
        SpeechOutput::with_config(Arc::new(UnavailableTts), SpeechOutputConfig::default()).unwrap();
    output.started = true;
    output.packets_sent = 6;
    output.playback_origin = Some(Instant::now() - Duration::from_millis(500));
    output.audio_starved_at = Some(Instant::now() - Duration::from_millis(61));
    output.packets.push_back(vec![1]);
    output.packets.push_back(vec![2]);

    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
    let reanchored_origin = output.playback_origin.expect("packet re-anchors playback");
    assert_eq!(
        output.packet_send_deadline(),
        Some(reanchored_origin + Duration::from_millis(180)),
        "the packet after resume must wait one frame instead of catching up"
    );
    assert!(
        output.poll().unwrap().is_none(),
        "the next packet must not be released in the same catch-up burst"
    );
}

#[test]
fn starvation_before_prebuffer_does_not_underflow_pacing_index() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::providers::tts::UnavailableTts;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let mut output =
        SpeechOutput::with_config(Arc::new(UnavailableTts), SpeechOutputConfig::default()).unwrap();
    output.started = true;
    output.packets_sent = 1;
    output.playback_origin = Some(Instant::now() - Duration::from_millis(120));
    output.audio_starved_at = Some(Instant::now() - Duration::from_millis(61));
    output.packets.push_back(vec![1]);

    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
}

#[test]
fn terminal_partial_frame_fades_to_zero_before_padding() {
    use crate::audio::fade_out_tail;

    let mut samples = vec![12_000_i16; 400];
    fade_out_tail(&mut samples);
    assert_eq!(samples.last(), Some(&0));
    assert!(samples[399] <= samples[398]);
    assert!(samples[399] < 12_000);
}

#[test]
fn next_segment_starts_while_previous_audio_is_queued() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{audio::PcmF32Mono, providers::TtsProvider};
    use std::sync::{Arc, Mutex};

    struct RecordingTts(Arc<Mutex<Vec<String>>>);
    impl TtsProvider for RecordingTts {
        fn adapter(&self) -> &'static str {
            "recording"
        }
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            let captured_0 = self.0.clone();

            Ok(crate::providers::tts::test_support::worker(
                move |request, _original, _cancelled, on_pcm| {
                    let text = request.text.as_str();

                    captured_0.lock().unwrap().push(text.into());
                    on_pcm(PcmF32Mono::new(vec![0.1; 2_880 * 10], 48_000))
                },
            ))
        }
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut output = SpeechOutput::with_config(
        Arc::new(RecordingTts(Arc::clone(&calls))),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    output.push_delta("Câu thứ nhất. Câu thứ hai. ").unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(output.poll().unwrap().is_none());
    assert!(!output.packets.is_empty());
    assert!(
        matches!(
            output.poll().unwrap(),
            Some(SpeechOutputEvent::SegmentReady { .. })
        ),
        "next segment must be announced before first audio queue drains"
    );
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
    assert_eq!(
        calls.lock().unwrap().len(),
        2,
        "second synthesis must overlap first playback"
    );
}

#[test]
fn prebuffered_audio_does_not_drain_before_nominal_playback_ends() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{audio::PcmF32Mono, providers::TtsProvider};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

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
                    on_pcm(PcmF32Mono::new(vec![0.1; 2_880 * 2], 48_000))
                },
            ))
        }
    }
    let mut output =
        SpeechOutput::with_config(Arc::new(ShortTts), SpeechOutputConfig::default()).unwrap();
    output.push_delta("Một câu ngắn.").unwrap();
    output.finish_input().unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::AudioPacket(_))
    ));
    assert!(output.playback_end_deadline.unwrap() > Instant::now() + Duration::from_millis(60));
    assert!(
        output.poll().unwrap().is_none(),
        "tts:stop must wait for buffered playback"
    );
    output.playback_end_deadline = Some(Instant::now() - Duration::from_millis(1));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Drained)
    ));
}

#[test]
fn splits_unicode_only_at_complete_sentence_boundary() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig {
        min_chars: 4,
        soft_break_min_chars: 8,
        max_chars: 10,
        pending_segments: 2,
    });
    assert_eq!(segmenter.push("Xin chao。Tiep"), ["Xin chao。"]);
    assert_eq!(segmenter.push(" tuc rat dai"), ["Tiep tuc"]);
    assert_eq!(segmenter.finish(), Some("rat dai".into()));
}

#[test]
fn holds_fragmented_vietnamese_deltas_until_the_complete_sentence_boundary() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());

    for delta in ["Xin", " ch", "ào"] {
        assert!(
            segmenter.push(delta).is_empty(),
            "fragment {delta:?} must not be submitted to TTS"
        );
    }
    assert_eq!(segmenter.push("!"), ["Xin chào!"]);
    for delta in [
        " M", "ình", " có", " thể", " giúp", " gì", " cho", " bạn", " hôm", " nay",
    ] {
        assert!(segmenter.push(delta).is_empty());
    }

    assert_eq!(
        segmenter.push("?"),
        ["Mình có thể giúp gì cho bạn hôm nay?"]
    );
    assert_eq!(segmenter.finish(), None);
}

#[test]
fn does_not_send_a_partial_version_to_tts_when_decimal_dots_span_deltas() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    assert!(segmenter.push("Phiên bản phần mềm hiện là v1.").is_empty());
    assert_eq!(
        segmenter.push("2.3 và đã sẵn sàng. "),
        ["Phiên bản phần mềm hiện là v1.2.3 và đã sẵn sàng."]
    );
    assert_eq!(segmenter.finish(), None);
}

#[test]
fn emits_a_complete_sentence_before_the_llm_finishes() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    assert_eq!(
        segmenter.push("Phản hồi âm thanh hoàn chỉnh cho Reference Client. "),
        ["Phản hồi âm thanh hoàn chỉnh cho Reference Client."]
    );
    assert_eq!(segmenter.finish(), None);
}

#[test]
fn bounded_split_prevents_an_unfinished_sentence_from_growing_unbounded() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig {
        min_chars: 4,
        soft_break_min_chars: 8,
        max_chars: 10,
        pending_segments: 2,
    });
    assert_eq!(segmenter.push("abcdefghij"), ["abcdefghij"]);
    assert!(segmenter.push("klm next").is_empty());
    assert_eq!(segmenter.finish(), Some("klm next".into()));
}

#[test]
fn hard_splits_a_long_token_at_unicode_char_boundaries() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig {
        min_chars: 4,
        soft_break_min_chars: 8,
        max_chars: 10,
        pending_segments: 2,
    });
    assert_eq!(
        segmenter.push("abcdefghijklmnopqrstu"),
        ["abcdefghij", "klmnopqrst"]
    );
    assert_eq!(segmenter.finish(), Some("u".into()));
}

#[test]
fn long_unpunctuated_delta_does_not_become_backpressure() {
    use super::SpeechOutput;
    use crate::providers::tts::UnavailableTts;
    use std::sync::Arc;

    let mut output = SpeechOutput::with_config(
        Arc::new(UnavailableTts),
        SpeechOutputConfig {
            min_chars: 4,
            soft_break_min_chars: 8,
            max_chars: 10,
            pending_segments: 8,
        },
    )
    .unwrap();

    assert!(output.push_delta("abcdefghijklmnopqrstu").is_ok());
}

#[test]
fn short_hard_sentence_is_flushed_immediately() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    for delta in ["Xin", " ch", "ào"] {
        assert!(segmenter.push(delta).is_empty());
    }
    assert_eq!(segmenter.push("!"), ["Xin chào!"]);
    assert!(
        segmenter
            .push(" Mình có thể giúp gì cho bạn hôm nay")
            .is_empty()
    );
    assert_eq!(
        segmenter.push("?"),
        ["Mình có thể giúp gì cho bạn hôm nay?"]
    );
}

#[test]
fn soft_punctuation_is_preferred_before_a_hard_length_split() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig {
        min_chars: 4,
        soft_break_min_chars: 8,
        max_chars: 10,
        pending_segments: 2,
    });
    assert_eq!(
        segmenter.push("one two, three four"),
        ["one two,", "three fou"]
    );
    assert_eq!(segmenter.finish(), Some("r".into()));
}

#[test]
fn sanitizes_tts_input_to_unicode_words_with_decimal_separators() {
    assert_eq!(sanitize_tts_text("**Xin chào!** 😊"), "Xin chào.");
    assert_eq!(
        sanitize_tts_text("### Kết quả:\n- Bạn có thể **khởi động lại** server 🚀"),
        "Kết quả, . Bạn có thể khởi động lại server"
    );
    assert_eq!(
        sanitize_tts_text("Mình có thể giúp bạn #hôm_nay?"),
        "Mình có thể giúp bạn hôm nay."
    );
    assert_eq!(
        sanitize_tts_text("Ví dụ: - Bạn muốn xem **tình trạng thiết bị** (pin, kết nối, nhiệt độ."),
        "Ví dụ, . Bạn muốn xem tình trạng thiết bị pin, kết nối, nhiệt độ."
    );
}

#[test]
fn converts_tts_punctuation_to_pause_markers() {
    assert_eq!(
        sanitize_tts_text("Lưu ý: nói chậm; ngắt rõ! Được không?"),
        "Lưu ý, nói chậm, ngắt rõ. Được không."
    );
}

#[test]
fn converts_list_hyphens_to_tts_sentence_breaks() {
    assert_eq!(
        sanitize_tts_text("Các bước\n- Khởi động lại server\n- Kiểm tra kết nối"),
        "Các bước . Khởi động lại server . Kiểm tra kết nối"
    );
}

#[test]
fn retains_periods_and_commas_while_replacing_other_special_characters() {
    let text = sanitize_tts_text("Hôm nay là Tuesday, 23/09/2026 12:54:56 UTC.");
    assert_eq!(text, "Hôm nay là Tuesday, 23 09 2026 12,54,56 UTC.");
}

#[test]
fn removes_json_command_across_deltas_before_sentence_delivery() {
    let mut filter = super::JsonFilter::default();
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    let mut segments = Vec::new();
    for delta in [
        "{\"cmd\": \"date '+%A, %d/%m/",
        "%Y %H:%M:%S %Z'\"}Hôm nay là Tuesday, ",
        "23/09/2026 12:54:56 UTC.",
    ] {
        segments.extend(segmenter.push(&filter.push(delta)));
    }
    segments.extend(segmenter.push(&filter.finish()));
    segments.extend(segmenter.finish());
    assert_eq!(segments, ["Hôm nay là Tuesday, 23/09/2026 12:54:56 UTC."]);
}

#[test]
fn json_filter_handles_escaped_braces_and_keeps_non_json_braces() {
    let mut filter = super::JsonFilter::default();
    assert_eq!(
        filter.push("Xin {\"note\": \"brace } and \\\"quote\\\"\"}chào {bạn}."),
        "Xin chào {bạn}."
    );
    assert_eq!(filter.push("Mời [1, {\"cmd\": \"skip\"}] bạn."), "Mời bạn.");
    assert_eq!(filter.finish(), "");
}

#[test]
fn segment_ready_keeps_display_text_while_tts_receives_sanitized_text() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use crate::{audio::PcmF32Mono, providers::TtsProvider};
    use std::sync::{Arc, Mutex};

    struct RecordingTts(Arc<Mutex<Vec<String>>>);
    impl TtsProvider for RecordingTts {
        fn adapter(&self) -> &'static str {
            "recording_tts"
        }
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            let captured_0 = self.0.clone();

            Ok(crate::providers::tts::test_support::worker(
                move |request, _original, _cancelled, on_pcm| {
                    let text = request.text.as_str();

                    captured_0.lock().unwrap().push(text.to_owned());
                    on_pcm(PcmF32Mono::new(vec![0.1; 2_880], 48_000))
                },
            ))
        }
    }

    let inputs = Arc::new(Mutex::new(Vec::new()));
    let mut output = SpeechOutput::with_config(
        Arc::new(RecordingTts(Arc::clone(&inputs))),
        SpeechOutputConfig::default(),
    )
    .unwrap();
    output.push_delta("**Lưu ý:** hãy nói chậm! 😊").unwrap();
    output.finish_input().unwrap();
    assert!(
        matches!(output.poll().unwrap(), Some(SpeechOutputEvent::SegmentReady { text }) if text == "**Lưu ý:** hãy nói chậm!")
    );
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    assert_eq!(*inputs.lock().unwrap(), ["Lưu ý, hãy nói chậm."]);

    output.cancel();
    output.push_delta("{\"cmd\": \"date '+%A, %d/%m/").unwrap();
    output
        .push_delta("%Y %H:%M:%S %Z'\"}Hôm nay là Tuesday, 23/09/2026 12:54:56 UTC.")
        .unwrap();
    output.finish_input().unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { text })
            if text == "Hôm nay là Tuesday, 23/09/2026 12:54:56 UTC."
    ));
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    assert_eq!(
        *inputs.lock().unwrap(),
        [
            "Lưu ý, hãy nói chậm.",
            "Hôm nay là Tuesday, 23 09 2026 12,54,56 UTC."
        ]
    );
}

#[test]
fn unspeakable_response_fails_instead_of_waiting_forever() {
    use super::{SpeechOutput, SpeechOutputError};
    use crate::providers::tts::UnavailableTts;
    use std::sync::Arc;

    let mut output =
        SpeechOutput::with_config(Arc::new(UnavailableTts), SpeechOutputConfig::default()).unwrap();
    output.push_delta("😊🚀").unwrap();
    assert_eq!(output.finish_input(), Err(SpeechOutputError::Synthesis));
}

#[test]
fn punctuation_only_response_fails_before_tts_submission() {
    use super::{SpeechOutput, SpeechOutputError};
    use crate::providers::tts::UnavailableTts;
    use std::sync::Arc;

    let mut output =
        SpeechOutput::with_config(Arc::new(UnavailableTts), SpeechOutputConfig::default()).unwrap();
    output.push_delta(".,").unwrap();
    assert_eq!(output.finish_input(), Err(SpeechOutputError::Synthesis));
}

#[tokio::test(start_paused = true)]
async fn progressing_tts_does_not_cut_playback_at_total_timeout() {
    use super::{MAX_BUFFERED_PACKETS, SpeechOutput, SpeechOutputEvent};
    use crate::{
        audio::PcmF32Mono,
        providers::TtsProvider,
        workers::{TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::{
        sync::{Arc, Mutex, mpsc},
        time::{Duration, Instant},
    };

    struct ControlledTts {
        release: Arc<Mutex<mpsc::Receiver<usize>>>,
        emitted: mpsc::Sender<()>,
    }
    impl TtsProvider for ControlledTts {
        fn adapter(&self) -> &'static str {
            "controlled-stream"
        }
        fn open_worker(
            &self,
        ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
            let captured_emitted = self.emitted.clone();
            let captured_release = self.release.clone();

            Ok(crate::providers::tts::test_support::worker(
                move |_request, _original, _cancelled, on_pcm| {
                    while let Ok(frames) = captured_release.lock().unwrap().recv() {
                        if frames == 0 {
                            break;
                        }
                        on_pcm(PcmF32Mono::new(vec![0.1; 2_880 * frames], 48_000))?;
                        captured_emitted.send(()).unwrap();
                    }
                    Ok(())
                },
            ))
        }
    }
    let (release_tx, release_rx) = mpsc::channel();
    let (emitted_tx, emitted_rx) = mpsc::channel();
    let provider: Arc<dyn TtsProvider> = Arc::new(ControlledTts {
        release: Arc::new(Mutex::new(release_rx)),
        emitted: emitted_tx,
    });
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                final_timeout: Duration::from_secs(15),
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test worker runtime configuration"),
    );
    let mut output =
        SpeechOutput::with_worker(provider, runtime, SpeechOutputConfig::default()).unwrap();
    output.push_delta("Một câu đang được phát đầy đủ.").unwrap();
    output.finish_input().unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { .. })
    ));
    output.poll().unwrap();
    release_tx.send(MAX_BUFFERED_PACKETS).unwrap();
    emitted_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Started)
    ));
    let mut sent = 0;
    for batch in 0..=4 {
        if batch > 0 {
            tokio::time::advance(Duration::from_secs(4)).await;
            release_tx.send(1).unwrap();
            emitted_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        loop {
            // Exercise production PCM conversion and packet delivery without real-time waits.
            output.playback_origin = Some(Instant::now() - Duration::from_secs(60));
            match output
                .poll()
                .expect("progressing synthesis must not cut playback")
            {
                Some(SpeechOutputEvent::AudioPacket(_)) => sent += 1,
                None => break,
                _ => panic!("unexpected playback event"),
            }
        }
    }
    release_tx.send(0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while output.active_worker.is_some() {
        assert!(Instant::now() < deadline, "worker did not finish");
        output.poll().unwrap();
        std::thread::yield_now();
    }
    assert_eq!(sent, MAX_BUFFERED_PACKETS + 4, "audio was truncated");
    output.playback_end_deadline = Some(Instant::now());
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::Drained)
    ));
}

#[test]
fn dropping_a_cancelled_output_closes_its_reopened_tts_stream() {
    use super::SpeechOutput;
    use crate::{
        providers::{TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker},
        workers::{TtsWorkerRuntime, WorkerRuntimeConfig},
    };
    use std::sync::{Arc, atomic::AtomicBool};

    struct SilentTts;
    impl TtsProvider for SilentTts {
        fn adapter(&self) -> &'static str {
            "stream-ownership"
        }

        fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
            Ok(Box::new(SilentTtsWorker))
        }
    }
    struct SilentTtsWorker;
    impl TtsWorker for SilentTtsWorker {
        fn synthesize(
            &mut self,
            _: &TtsSynthesisRequest,
            _: &AtomicBool,
            _: &mut dyn FnMut(crate::audio::PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError> {
            Ok(())
        }

        fn reset(&mut self) -> Result<(), TtsError> {
            Ok(())
        }
    }

    let provider: Arc<dyn TtsProvider> = Arc::new(SilentTts);
    let runtime = Arc::new(
        TtsWorkerRuntime::retained(
            Arc::clone(&provider),
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid test TTS runtime"),
    );
    let mut output = SpeechOutput::with_worker(
        Arc::clone(&provider),
        Arc::clone(&runtime),
        SpeechOutputConfig::default(),
    )
    .expect("valid speech output");
    // A Voice Session's actor cancels on drop, which reopens a stream for a next turn.
    output.cancel();
    drop(output);
    assert!(
        runtime.shutdown_acknowledged(),
        "an ended output must leave no stream registered on the shared TTS runtime"
    );
}

#[test]
fn a_dot_inside_an_abbreviation_does_not_end_the_sentence() {
    let mut segmenter = SentenceSegmenter::new(SpeechOutputConfig::default());
    let mut segments = Vec::new();
    for ch in "Trời ở TP.HCM hôm nay nắng. Mai mưa.".chars() {
        segments.extend(segmenter.push(ch.encode_utf8(&mut [0; 4])));
    }
    assert_eq!(segments, ["Trời ở TP.HCM hôm nay nắng."]);
    assert_eq!(segmenter.finish().as_deref(), Some("Mai mưa."));
}

#[test]
fn held_speech_is_synthesized_but_stays_silent_until_released() {
    use super::{SpeechOutput, SpeechOutputEvent};
    use std::sync::Arc;

    let mut output =
        SpeechOutput::with_config(Arc::new(HeldTts), SpeechOutputConfig::default()).unwrap();
    output.hold();
    output.push_delta("Câu thứ nhất. Câu thứ hai. ").unwrap();
    for _ in 0..5 {
        assert!(output.poll().unwrap().is_none());
    }
    assert!(output.has_audio());
    assert_eq!(
        output.segments_finished, 1,
        "only the first segment is made"
    );

    output.release_hold();
    assert!(matches!(
        output.poll().unwrap(),
        Some(SpeechOutputEvent::SegmentReady { text }) if text == "Câu thứ nhất."
    ));

    output.cancel();
    assert!(!output.has_audio());
    assert!(output.poll().unwrap().is_none());
}

struct HeldTts;

impl crate::providers::TtsProvider for HeldTts {
    fn adapter(&self) -> &'static str {
        "held"
    }

    fn open_worker(
        &self,
    ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
        Ok(Box::new(Self))
    }
}

impl crate::providers::TtsWorker for HeldTts {
    fn synthesize(
        &mut self,
        _: &crate::providers::TtsSynthesisRequest,
        _: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(crate::audio::PcmF32Mono) -> Result<(), crate::providers::TtsError>,
    ) -> Result<(), crate::providers::TtsError> {
        on_pcm(crate::audio::PcmF32Mono::new(vec![0.1; 24_000], 24_000))
    }

    fn reset(&mut self) -> Result<(), crate::providers::TtsError> {
        Ok(())
    }
}
