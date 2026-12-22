//! A `SessionActor` on its own worker runtimes, for tests that drive the actor directly.
#![allow(dead_code)]

use std::{sync::Arc, time::Duration};

use tokio::sync::mpsc;
use vela_server::{
    audio::VadSegmenterConfig,
    providers::ProviderSet,
    session::{
        ActiveTurnLimiter, OutboundMessage, SessionActor, SessionOpenError, SessionRuntimes,
        SessionSpec,
    },
    workers::{
        AsrWorkerRuntime, LlmRuntime, TtsWorkerRuntime, VadWorkerRuntime, WorkerRuntimeConfig,
    },
};

/// Runtimes for one session, opened on demand from `providers`.
pub fn session_runtimes(providers: &ProviderSet) -> SessionRuntimes {
    let config = WorkerRuntimeConfig::default;
    SessionRuntimes {
        asr: Arc::new(
            AsrWorkerRuntime::on_demand(providers.asr_provider(), config())
                .expect("valid test worker runtime configuration"),
        ),
        vad: Arc::new(
            VadWorkerRuntime::on_demand(providers.vad_provider(), config())
                .expect("valid test worker runtime configuration"),
        ),
        llm: Arc::new(LlmRuntime::new(
            providers.llm_provider(),
            1,
            Duration::from_secs(60),
        )),
        tts: Arc::new(
            TtsWorkerRuntime::retained(providers.tts_provider(), config())
                .expect("valid test worker runtime configuration"),
        ),
        active_turn_limiter: Arc::new(ActiveTurnLimiter::new(8)),
        vad_segmenter_config: VadSegmenterConfig::default(),
        pre_roll_samples: 4_800,
    }
}

pub fn session_spec(
    session_id: String,
    control: mpsc::Sender<OutboundMessage>,
    audio: mpsc::Sender<OutboundMessage>,
    max_capture_frames: usize,
    providers: Arc<ProviderSet>,
) -> SessionSpec {
    SessionSpec::minimal(
        session_id,
        control,
        audio,
        max_capture_frames,
        20,
        session_runtimes(&providers),
    )
}

pub fn session_actor(
    session_id: String,
    control: mpsc::Sender<OutboundMessage>,
    audio: mpsc::Sender<OutboundMessage>,
    max_capture_frames: usize,
    providers: Arc<ProviderSet>,
) -> Result<SessionActor, SessionOpenError> {
    SessionActor::new(session_spec(
        session_id,
        control,
        audio,
        max_capture_frames,
        providers,
    ))
}
