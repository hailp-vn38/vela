//! A Voice turn whose upstream stream is cut mid-sentence ends as a failed turn, and the partial
//! sentence it produced is never archived as a Delivered Assistant Response.

use super::admission_wait_tests::{actor_with_runtimes, set_test_llm_messages};
use super::*;
use crate::{
    audio::PcmF32Mono,
    providers::{
        LlmError, LlmEvent, LlmProvider, TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker,
        llm::{ChatMessage, LlmEventStream, LlmRequest},
    },
    workers::{LlmRuntime, TtsWorkerRuntime, WorkerRuntimeConfig},
};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

/// Streams the start of an answer, then closes the connection before the sentence ends.
struct CutLlm;

#[async_trait::async_trait]
impl LlmProvider for CutLlm {
    fn adapter(&self) -> &'static str {
        "cut-turn"
    }

    async fn stream(&self, _: LlmRequest) -> Result<LlmEventStream, LlmError> {
        Ok(Box::pin(futures_util::stream::iter(vec![Ok(
            LlmEvent::TextDelta("Xin chào, tôi đang".into()),
        )])))
    }
}

/// Speaks every request as a short tone, so the turn reaches speech delivery.
struct SpokenTts;

impl TtsProvider for SpokenTts {
    fn adapter(&self) -> &'static str {
        "cut-turn-tts"
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(Self))
    }
}

impl TtsWorker for SpokenTts {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        on_pcm(PcmF32Mono::new(vec![0.1; 8_640], 48_000))
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[tokio::test]
async fn a_turn_cut_mid_sentence_fails_and_archives_no_partial_answer() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(CutLlm),
        1,
        Duration::from_secs(30),
    ));
    let tts = Arc::new(
        TtsWorkerRuntime::retained(Arc::new(SpokenTts), WorkerRuntimeConfig::default())
            .expect("valid TTS runtime"),
    );
    let (mut actor, mut control) = actor_with_runtimes(Arc::clone(&runtime), tts);

    actor.error_tone = true;
    actor.begin_active_turn().expect("turn admitted");
    actor
        .commit_user_text("kể cho tôi nghe".to_owned())
        .expect("the user text is committed to the turn");
    set_test_llm_messages(&mut actor);
    let turn_id = actor.current_turn_id().expect("the turn is open");
    let generation = actor.generation;
    actor.start_llm_round(false);
    assert!(actor.llm_operation.is_some(), "the operation was admitted");

    // Wait for the operation's terminal event. A cut must end the turn through the failure path,
    // which advances the generation; a finished answer would not.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while actor.llm_operation.is_some() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the LLM operation did not terminate"
        );
        actor.pump_workers();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(
        actor.generation > generation,
        "the cut turn must end through the failure path"
    );

    let history = actor
        .dialogue_history
        .messages_for_prompt(turn_id)
        .expect("the turn history renders");
    assert!(
        history.iter().all(|message| !matches!(
            message,
            ChatMessage::AssistantText { content } if content.contains("Xin chào")
        )),
        "a cut sentence must not become a Delivered Assistant Response: {history:?}"
    );

    // The Device hears that the turn failed.
    assert_eq!(actor.speech_origin, SpeechOrigin::ErrorTone);
    actor.drain_speech_output();
    assert!(actor.tts_started);
    let frames = std::iter::from_fn(|| control.try_recv().ok()).collect::<Vec<_>>();
    assert!(
        frames
            .iter()
            .any(|frame| matches!(frame, OutboundMessage::BeginTurn { .. }))
    );

    // A tone that cannot be delivered ends the turn instead of starting another one.
    actor.tts_started = false;
    actor.fail_speech_delivery();
    assert!(actor.turn.is_none());

    // The next failed capture is a new failure, and is heard again.
    actor.finish_failed_turn();
    assert!(actor.turn.is_some());
}

#[tokio::test]
async fn an_empty_delta_before_a_tool_call_does_not_hold_later_speech() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(CutLlm),
        1,
        Duration::from_secs(30),
    ));
    let tts = Arc::new(
        TtsWorkerRuntime::retained(Arc::new(SpokenTts), WorkerRuntimeConfig::default())
            .expect("valid TTS runtime"),
    );
    let (mut actor, _control) = actor_with_runtimes(runtime, tts);
    actor.begin_active_turn().expect("turn admitted");
    let identity = actor.next_worker_identity().unwrap();
    actor.llm_operation = Some(identity.clone());
    actor.llm_round = Some(LlmRoundBuffer::default());
    actor.on_llm_event(LlmRuntimeEvent::TextDelta {
        identity,
        text: String::new(),
    });

    actor.speech_output.push_delta("Tạm biệt nhé. ").unwrap();
    assert!(actor.speech_output.poll().unwrap().is_some());
}

#[tokio::test]
async fn prose_before_a_tool_call_is_synthesized_ahead_and_never_heard() {
    let runtime = Arc::new(LlmRuntime::new(
        Arc::new(CutLlm),
        1,
        Duration::from_secs(30),
    ));
    let tts = Arc::new(
        TtsWorkerRuntime::retained(Arc::new(SpokenTts), WorkerRuntimeConfig::default())
            .expect("valid TTS runtime"),
    );
    let (mut actor, mut control) = actor_with_runtimes(runtime, tts);
    actor.begin_active_turn().expect("turn admitted");
    let identity = actor.next_worker_identity().unwrap();
    actor.llm_operation = Some(identity.clone());
    actor.llm_round = Some(LlmRoundBuffer::default());

    actor.on_llm_event(LlmRuntimeEvent::TextDelta {
        identity: identity.clone(),
        text: "Để tôi xem. Chờ một chút nhé.".into(),
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !actor.speech_output.has_audio() {
        assert!(std::time::Instant::now() < deadline, "nothing synthesized");
        actor.drain_speech_output();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(!actor.tts_started);

    actor.on_llm_event(LlmRuntimeEvent::ToolCall {
        identity,
        call: crate::providers::llm::ToolCall {
            id: "call-1".into(),
            name: "lookup".into(),
            arguments: serde_json::json!({}),
            signature: None,
        },
    });
    actor.drain_speech_output();
    assert!(!actor.speech_output.has_audio());
    assert!(!actor.tts_started);
    assert!(control.try_recv().is_err(), "nothing reached the client");
}
