use super::*;
use crate::{
    audio::VadSegmenterConfig,
    providers::{LlmError, LlmProvider, TtsProvider, llm::LlmEventStream, tts::UnavailableTts},
    session::ActiveTurnLimiter,
    workers::{
        AsrWorkerRuntime, LlmRuntime, TtsWorkerRuntime, VadWorkerRuntime, WorkerRuntimeConfig,
    },
};
use std::{sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

struct PendingLlm;

struct FailedVoiceTts;

impl TtsProvider for FailedVoiceTts {
    fn adapter(&self) -> &'static str {
        "admission-wait-failure"
    }

    fn open_worker(
        &self,
    ) -> Result<Box<dyn crate::providers::TtsWorker>, crate::providers::TtsError> {
        Ok(Box::new(Self))
    }
}

impl crate::providers::TtsWorker for FailedVoiceTts {
    fn synthesize(
        &mut self,
        _: &crate::providers::TtsSynthesisRequest,
        _: &std::sync::atomic::AtomicBool,
        _: &mut dyn FnMut(crate::audio::PcmF32Mono) -> Result<(), crate::providers::TtsError>,
    ) -> Result<(), crate::providers::TtsError> {
        Err(crate::providers::TtsError::RemoteTask)
    }

    fn reset(&mut self) -> Result<(), crate::providers::TtsError> {
        Ok(())
    }
}

#[async_trait::async_trait]
impl LlmProvider for PendingLlm {
    fn adapter(&self) -> &'static str {
        "admission-wait-pending"
    }

    async fn stream(
        &self,
        _: crate::providers::llm::LlmRequest,
    ) -> Result<LlmEventStream, LlmError> {
        Ok(Box::pin(futures_util::stream::pending()))
    }
}

fn actor_with_runtimes(
    runtime: Arc<LlmRuntime>,
    tts: Arc<TtsWorkerRuntime>,
) -> (SessionActor, mpsc::Receiver<OutboundMessage>) {
    let asr = Arc::new(
        AsrWorkerRuntime::on_demand(
            Arc::new(crate::providers::asr::UnavailableAsr),
            WorkerRuntimeConfig::default(),
        )
        .expect("valid ASR runtime"),
    );
    let vad = Arc::new(
        VadWorkerRuntime::on_demand(
            Arc::new(crate::providers::vad::UnavailableVad),
            WorkerRuntimeConfig::default(),
        )
        .expect("valid VAD runtime"),
    );
    let (control, control_rx) = mpsc::channel(8);
    let (audio, _) = mpsc::channel(8);
    let actor = SessionActor::new_with_runtimes_and_limiter(
        "wait-session".into(),
        control,
        audio,
        2,
        20,
        crate::session::SessionRuntimes {
            job_submit: None,
            asr,
            vad,
            llm: runtime,
            tts,
            active_turn_limiter: Arc::new(ActiveTurnLimiter::new(2)),
            vad_segmenter_config: VadSegmenterConfig::default(),
            pre_roll_samples: 4_800,
        },
    )
    .expect("actor audio pipeline initializes");
    (actor, control_rx)
}

fn actor_with_llm(runtime: Arc<LlmRuntime>) -> (SessionActor, mpsc::Receiver<OutboundMessage>) {
    let tts_provider: Arc<dyn TtsProvider> = Arc::new(UnavailableTts);
    let tts = Arc::new(
        TtsWorkerRuntime::retained(tts_provider, WorkerRuntimeConfig::default())
            .expect("valid TTS runtime"),
    );
    actor_with_runtimes(runtime, tts)
}

fn set_test_llm_messages(actor: &mut SessionActor) {
    actor.llm_messages = vec![
        ChatMessage::System {
            content: "test system prompt".into(),
        },
        ChatMessage::User {
            content: "test request".into(),
        },
    ];
}

#[tokio::test]
async fn actor_polls_llm_wait_and_generation_change_drops_it_before_new_turn() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let (mut actor, _) = actor_with_llm(Arc::clone(&runtime));
    actor = actor.with_voice_admission_wait(Some(Duration::from_secs(1)));
    let mut events = runtime.register_session("wait-session", 8);
    let held_identity = WorkerIdentity::new("wait-session", 90, 90);
    let held_cancellation = CancellationToken::new();
    runtime
        .start(
            held_identity,
            crate::providers::llm::LlmRequest::text_turn("hold capacity".into()),
            held_cancellation.clone(),
        )
        .expect("holder starts before actor waits");

    actor.begin_active_turn().expect("turn admitted");
    set_test_llm_messages(&mut actor);
    actor.start_llm_round(false);
    assert!(actor.pending_llm_start.is_some());
    assert!(actor.llm_operation.is_none());

    // Barge-in cancels the pending producer; the generation advance invalidates its ticket.
    actor.interrupt_active_turn();
    assert!(actor.advance_generation());
    assert!(actor.pending_llm_start.is_none());
    held_cancellation.cancel();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .expect("holder observes cancellation")
            .expect("session route remains registered"),
        LlmRuntimeEvent::Cancelled { .. }
    ));
    let release_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while runtime.active_work() != 0 {
        assert!(
            tokio::time::Instant::now() < release_deadline,
            "holder permit did not drop"
        );
        tokio::task::yield_now().await;
    }

    actor.turn = None;
    actor
        .begin_active_turn()
        .expect("replacement turn admitted");
    set_test_llm_messages(&mut actor);
    actor.start_llm_round(false);
    assert!(actor.pending_llm_start.is_none());
    assert!(actor.llm_operation.is_some());
    actor.cancel_llm();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .expect("replacement observes cancellation")
            .expect("session route remains registered"),
        LlmRuntimeEvent::Cancelled { .. }
    ));
}

#[tokio::test]
async fn actor_keeps_legacy_llm_fail_fast_when_admission_wait_is_zero() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let (mut actor, _) = actor_with_llm(Arc::clone(&runtime));
    actor = actor.with_voice_admission_wait(None);
    let held_identity = WorkerIdentity::new("wait-session", 90, 90);
    runtime
        .start(
            held_identity,
            crate::providers::llm::LlmRequest::text_turn("hold capacity".into()),
            CancellationToken::new(),
        )
        .expect("holder starts before actor turn");

    actor.begin_active_turn().expect("turn admitted");
    set_test_llm_messages(&mut actor);
    actor.start_llm_round(false);

    assert!(actor.pending_llm_start.is_none());
    assert!(actor.llm_operation.is_none());
    assert!(actor.turn.is_none());
}

#[test]
fn actor_refuses_expired_tts_wait_without_starting_playback() {
    let llm = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let tts_provider: Arc<dyn TtsProvider> = Arc::new(FailedVoiceTts);
    let tts = Arc::new(
        TtsWorkerRuntime::retained(
            tts_provider,
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid TTS runtime"),
    );
    let held_stream = tts.begin_stream();
    let held_lease = tts
        .start_in_stream(held_stream, "occupy TTS capacity".into())
        .expect("holder occupies TTS capacity");
    let finish_deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        assert!(
            std::time::Instant::now() < finish_deadline,
            "holder worker did not fail"
        );
        if matches!(
            tts.poll(held_lease),
            Ok(Some(crate::workers::TtsWorkerEvent::Failed(_)))
        ) {
            break;
        }
        std::thread::yield_now();
    }
    let (mut actor, mut control) = actor_with_runtimes(llm, Arc::clone(&tts));
    actor = actor.with_voice_admission_wait(Some(Duration::from_millis(10)));
    actor.begin_active_turn().expect("turn admitted");
    actor
        .speech_output
        .push_delta("A response sentence.")
        .unwrap();
    actor.speech_output.finish_input().unwrap();

    let now = std::time::Instant::now();
    actor.drain_speech_output_at(now);
    assert!(!actor.tts_started);
    actor.drain_speech_output_at(now + Duration::from_millis(1));
    assert_eq!(tts.active_work(), 1);
    assert!(!actor.tts_started);
    actor.drain_speech_output_at(now + Duration::from_millis(11));

    assert!(!actor.tts_started);
    assert_eq!(actor.turn_status_outcome, "failed");
    assert!(actor.turn.is_none());
    while let Ok(message) = control.try_recv() {
        assert!(!matches!(message, OutboundMessage::BeginTurn { .. }));
    }
    tts.close_stream(held_stream);
    assert_eq!(tts.active_work(), 0);
}

#[test]
fn actor_keeps_legacy_tts_fail_fast_when_admission_wait_is_zero() {
    let llm = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let tts_provider: Arc<dyn TtsProvider> = Arc::new(FailedVoiceTts);
    let tts = Arc::new(
        TtsWorkerRuntime::retained(
            tts_provider,
            WorkerRuntimeConfig {
                max_workers: 1,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
        )
        .expect("valid TTS runtime"),
    );
    let held_stream = tts.begin_stream();
    let held_lease = tts
        .start_in_stream(held_stream, "occupy TTS capacity".into())
        .expect("holder occupies TTS capacity");
    let finish_deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        assert!(
            std::time::Instant::now() < finish_deadline,
            "holder worker did not fail"
        );
        if matches!(
            tts.poll(held_lease),
            Ok(Some(crate::workers::TtsWorkerEvent::Failed(_)))
        ) {
            break;
        }
        std::thread::yield_now();
    }
    let (mut actor, mut control) = actor_with_runtimes(llm, Arc::clone(&tts));
    // None represents the configured zero wait and must retain direct fail-fast start.
    actor = actor.with_voice_admission_wait(None);
    actor.begin_active_turn().expect("turn admitted");
    actor
        .speech_output
        .push_delta("A response sentence.")
        .unwrap();
    actor.speech_output.finish_input().unwrap();

    actor.drain_speech_output_at(std::time::Instant::now());
    assert!(!actor.tts_started);
    actor.drain_speech_output_at(std::time::Instant::now());

    assert!(!actor.tts_started);
    assert_eq!(actor.turn_status_outcome, "failed");
    assert!(actor.turn.is_none());
    while let Ok(message) = control.try_recv() {
        assert!(!matches!(message, OutboundMessage::BeginTurn { .. }));
    }
    tts.close_stream(held_stream);
    assert_eq!(tts.active_work(), 0);
}
