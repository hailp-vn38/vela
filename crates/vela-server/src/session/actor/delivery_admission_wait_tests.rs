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
use tracing_subscriber::layer::SubscriberExt;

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

pub(super) fn actor_with_runtimes(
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

pub(super) fn set_test_llm_messages(actor: &mut SessionActor) {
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
async fn llm_wait_grant_emits_structured_events_and_updates_exported_histogram() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let (mut actor, _) = actor_with_llm(Arc::clone(&runtime));
    let metrics = Arc::new(crate::services::provider_runtime::RuntimeMetrics::default());
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        32, 16,
    ));
    actor = actor
        .with_runtime_metrics(Some(Arc::clone(&metrics)))
        .with_voice_admission_wait(Some(Duration::from_secs(1)));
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
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || actor.start_llm_round(false),
    );
    let poll_at = std::time::Instant::now() + Duration::from_millis(200);
    let expected_waited_ms = actor
        .pending_llm_start
        .as_ref()
        .expect("LLM start waits while capacity is occupied")
        .wait
        .waited_ms(poll_at);
    assert!((200..=250).contains(&expected_waited_ms));
    held_cancellation.cancel();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .expect("holder observes cancellation")
            .expect("session route remains registered"),
        LlmRuntimeEvent::Cancelled { .. }
    ));
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || actor.poll_llm_start_wait(poll_at),
    );

    let logs = hub
        .query(&crate::services::system_logs::LogFilter::default())
        .unwrap();
    let admission_events: Vec<_> = logs
        .items
        .iter()
        .filter(|entry| {
            matches!(
                entry.event.as_deref(),
                Some(
                    "voice_admission_waiting"
                        | "voice_admission_granted"
                        | "voice_admission_refused"
                )
            )
        })
        .collect();
    assert_eq!(admission_events.len(), 2);
    assert_eq!(
        admission_events[0].event.as_deref(),
        Some("voice_admission_waiting")
    );
    assert_eq!(
        admission_events[1].event.as_deref(),
        Some("voice_admission_granted")
    );
    for event in &admission_events {
        assert_eq!(event.subsystem, "voice.llm");
        assert_eq!(
            event.fields.get("workload"),
            Some(&serde_json::json!("llm"))
        );
        assert_eq!(event.correlation.turn_id, Some(1));
        assert_eq!(event.correlation.generation, Some(0));
    }
    assert_eq!(
        admission_events[1].fields.get("waited_ms"),
        Some(&serde_json::json!(expected_waited_ms))
    );
    assert_eq!(
        metrics.snapshot()["voice_admission_wait_ms"]["workloads"]["llm"]["granted"]["count"],
        1
    );

    actor.cancel_llm();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .expect("actor observes cancellation")
            .expect("session route remains registered"),
        LlmRuntimeEvent::Cancelled { .. }
    ));
}

#[test]
fn tts_wait_grant_records_s1_sample_after_capacity_is_released() {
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
    let (mut actor, _control) = actor_with_runtimes(llm, Arc::clone(&tts));
    let metrics = Arc::new(crate::services::provider_runtime::RuntimeMetrics::default());
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        32, 16,
    ));
    actor = actor
        .with_runtime_metrics(Some(Arc::clone(&metrics)))
        .with_voice_admission_wait(Some(Duration::from_secs(1)));
    actor.begin_active_turn().expect("turn admitted");
    actor
        .speech_output
        .push_delta("A response sentence.")
        .unwrap();
    actor.speech_output.finish_input().unwrap();
    let now = std::time::Instant::now();

    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || actor.drain_speech_output_at(now),
    );
    tts.close_stream(held_stream);
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || actor.drain_speech_output_at(now + Duration::from_millis(200)),
    );

    let logs = hub
        .query(&crate::services::system_logs::LogFilter::default())
        .unwrap();
    let events: Vec<_> = logs
        .items
        .iter()
        .filter(|entry| {
            matches!(
                entry.event.as_deref(),
                Some(
                    "voice_admission_waiting"
                        | "voice_admission_granted"
                        | "voice_admission_refused"
                )
            )
        })
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event.as_deref(), Some("voice_admission_waiting"));
    assert_eq!(events[1].event.as_deref(), Some("voice_admission_granted"));
    assert_eq!(events[0].subsystem, "voice.tts");
    assert_eq!(
        events[1].fields.get("waited_ms"),
        Some(&serde_json::json!(200))
    );
    assert_eq!(
        events[1].fields.get("workload"),
        Some(&serde_json::json!("tts"))
    );
    assert_eq!(events[1].correlation.turn_id, Some(1));
    assert_eq!(events[1].correlation.generation, Some(0));
    assert_eq!(
        metrics.snapshot()["voice_admission_wait_ms"]["workloads"]["tts"]["granted"]["count"],
        1
    );
    actor.speech_output.release();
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
    let metrics = Arc::new(crate::services::provider_runtime::RuntimeMetrics::default());
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        32, 16,
    ));
    actor = actor.with_runtime_metrics(Some(Arc::clone(&metrics)));
    actor = actor.with_voice_admission_wait(Some(Duration::from_millis(10)));
    actor.begin_active_turn().expect("turn admitted");
    actor
        .speech_output
        .push_delta("A response sentence.")
        .unwrap();
    actor.speech_output.finish_input().unwrap();

    let now = std::time::Instant::now();
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || {
            actor.drain_speech_output_at(now);
            assert!(!actor.tts_started);
            actor.drain_speech_output_at(now + Duration::from_millis(1));
            assert_eq!(tts.active_work(), 1);
            assert!(!actor.tts_started);
            actor.drain_speech_output_at(now + Duration::from_millis(11));
        },
    );

    assert!(!actor.tts_started);
    assert_eq!(actor.turn_status_outcome, "failed");
    assert!(actor.turn.is_none());
    while let Ok(message) = control.try_recv() {
        assert!(!matches!(message, OutboundMessage::BeginTurn { .. }));
    }
    tts.close_stream(held_stream);
    assert_eq!(tts.active_work(), 0);

    let logs = hub
        .query(&crate::services::system_logs::LogFilter::default())
        .unwrap();
    let events: Vec<_> = logs
        .items
        .iter()
        .filter(|entry| {
            matches!(
                entry.event.as_deref(),
                Some(
                    "voice_admission_waiting"
                        | "voice_admission_granted"
                        | "voice_admission_refused"
                )
            )
        })
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event.as_deref(), Some("voice_admission_waiting"));
    assert_eq!(events[0].subsystem, "voice.tts");
    assert_eq!(
        events[0].fields.get("workload"),
        Some(&serde_json::json!("tts"))
    );
    assert_eq!(events[0].correlation.turn_id, Some(1));
    assert_eq!(events[0].correlation.generation, Some(0));
    assert_eq!(events[1].event.as_deref(), Some("voice_admission_refused"));
    assert_eq!(
        events[1].fields.get("waited_ms"),
        Some(&serde_json::json!(11))
    );
    assert_eq!(
        events[1].fields.get("workload"),
        Some(&serde_json::json!("tts"))
    );
    assert_eq!(events[1].correlation.turn_id, Some(1));
    assert_eq!(events[1].correlation.generation, Some(0));
    assert_eq!(
        metrics.snapshot()["voice_admission_wait_ms"]["workloads"]["tts"]["refused"]["count"],
        1
    );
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

fn admission_log_events(
    hub: &crate::services::system_logs::SystemLogHub,
) -> Vec<crate::services::system_logs::StructuredLogEntry> {
    hub.query(&crate::services::system_logs::LogFilter::default())
        .unwrap()
        .items
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.event.as_deref(),
                Some(
                    "voice_admission_waiting"
                        | "voice_admission_granted"
                        | "voice_admission_refused"
                )
            )
        })
        .collect()
}

#[tokio::test]
async fn actor_refuses_expired_llm_wait_through_the_start_failure_path() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(PendingLlm),
        1,
        Duration::from_secs(30),
    ));
    let (mut actor, _) = actor_with_llm(Arc::clone(&runtime));
    let metrics = Arc::new(crate::services::provider_runtime::RuntimeMetrics::default());
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        32, 16,
    ));
    actor = actor
        .with_runtime_metrics(Some(Arc::clone(&metrics)))
        .with_voice_admission_wait(Some(Duration::from_millis(10)));
    let held_cancellation = CancellationToken::new();
    runtime
        .start(
            WorkerIdentity::new("wait-session", 90, 90),
            crate::providers::llm::LlmRequest::text_turn("hold capacity".into()),
            held_cancellation.clone(),
        )
        .expect("holder starts before actor waits");

    actor.begin_active_turn().expect("turn admitted");
    set_test_llm_messages(&mut actor);
    let subscriber = || {
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        ))
    };
    tracing::subscriber::with_default(subscriber(), || actor.start_llm_round(false));
    assert!(actor.pending_llm_start.is_some());
    let expired = std::time::Instant::now() + Duration::from_millis(11);
    tracing::subscriber::with_default(subscriber(), || actor.poll_llm_start_wait(expired));

    // S2 for LLM: the turn ends like a provider failure and nothing was started.
    assert!(actor.pending_llm_start.is_none());
    assert!(actor.llm_operation.is_none());
    assert!(actor.turn.is_none());
    let events = admission_log_events(&hub);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event.as_deref(), Some("voice_admission_waiting"));
    assert_eq!(events[1].event.as_deref(), Some("voice_admission_refused"));
    assert_eq!(events[1].subsystem, "voice.llm");
    let waited_ms = events[1].fields["waited_ms"].as_u64().unwrap();
    assert!(
        waited_ms >= 11,
        "refusal reports the full wait, got {waited_ms}"
    );
    assert_eq!(
        metrics.snapshot()["voice_admission_wait_ms"]["workloads"]["llm"]["refused"]["count"],
        1
    );
    held_cancellation.cancel();
}

#[test]
fn actor_barge_in_drops_tts_wait_without_capacity_refusal() {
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
    while !matches!(
        tts.poll(held_lease),
        Ok(Some(crate::workers::TtsWorkerEvent::Failed(_)))
    ) {
        assert!(
            std::time::Instant::now() < finish_deadline,
            "holder worker did not fail"
        );
        std::thread::yield_now();
    }
    let (mut actor, _control) = actor_with_runtimes(llm, Arc::clone(&tts));
    let metrics = Arc::new(crate::services::provider_runtime::RuntimeMetrics::default());
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        32, 16,
    ));
    actor = actor
        .with_runtime_metrics(Some(Arc::clone(&metrics)))
        .with_voice_admission_wait(Some(Duration::from_secs(1)));
    actor.begin_active_turn().expect("turn admitted");
    actor
        .speech_output
        .push_delta("A response sentence.")
        .unwrap();
    actor.speech_output.finish_input().unwrap();

    let now = std::time::Instant::now();
    tracing::subscriber::with_default(
        tracing_subscriber::registry().with(crate::services::system_logs::LogHubLayer::new(
            Arc::clone(&hub),
        )),
        || {
            actor.drain_speech_output_at(now);
            actor.drain_speech_output_at(now + Duration::from_millis(1));
            // S3: barge-in while the first segment waits.
            actor.interrupt_active_turn();
            assert!(actor.advance_generation());
            actor.drain_speech_output_at(now + Duration::from_millis(2));
        },
    );

    let events = admission_log_events(&hub);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event.as_deref(), Some("voice_admission_waiting"));
    assert_eq!(
        metrics.snapshot()["voice_admission_wait_ms"]["workloads"]["tts"]["refused"]["count"],
        0
    );

    // The dropped wait left the FIFO queue: a new waiter is first once capacity is free.
    let next_stream = tts.begin_stream();
    let mut next = match tts.start_in_stream_or_wait(
        next_stream,
        "next turn".into(),
        now + Duration::from_millis(3),
        now + Duration::from_secs(1),
    ) {
        crate::workers::TtsStreamStart::Waiting(wait) => wait,
        _ => panic!("held capacity should create the next wait"),
    };
    tts.close_stream(held_stream);
    assert!(matches!(
        next.poll(now + Duration::from_millis(4)),
        crate::workers::TtsStreamStartPoll::Started(_)
    ));
}
