use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use super::config::ChillAudioTaskTtsConfig;
use crate::{
    audio::PcmF32Mono,
    providers::{
        chillaudio_task::{TaskClient, TaskError, voices},
        tts::{
            TtsDiagnosticRequest, TtsError, TtsProvider, TtsSynthesisRequest, TtsWorker,
            chillaudio::provider::decode_mp3,
        },
    },
};

/// Bounds one create, poll and download round trip.
const TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct ChillAudioTaskTtsProvider {
    config: ChillAudioTaskTtsConfig,
}

impl ChillAudioTaskTtsProvider {
    pub(crate) fn new(config: ChillAudioTaskTtsConfig) -> Self {
        Self { config }
    }
}

impl TtsProvider for ChillAudioTaskTtsProvider {
    fn adapter(&self) -> &'static str {
        "chillaudio_task_tts"
    }

    fn validate_diagnostic(&self, request: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        let voice = request.voice.as_deref().unwrap_or(&self.config.voice);
        let voice = voices::find(voice).ok_or_else(|| TtsError::UnsupportedVoice(voice.into()))?;
        match request.language.as_deref() {
            Some(language) if language != voice.language => {
                Err(TtsError::UnsupportedLanguage(language.into()))
            }
            _ => Ok(()),
        }
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|_| TtsError::Failed)?;
        Ok(Box::new(ChillAudioTaskTtsWorker {
            runtime,
            client: TaskClient::new(TIMEOUT).map_err(|_| TtsError::RemoteConnection)?,
            voice: self.config.voice.clone(),
        }))
    }
}

struct ChillAudioTaskTtsWorker {
    runtime: tokio::runtime::Runtime,
    client: TaskClient,
    voice: String,
}

impl TtsWorker for ChillAudioTaskTtsWorker {
    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        cancelled: &AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        if cancelled.load(Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        let voice = request
            .selection
            .voice()
            .filter(|voice| !voice.is_empty())
            .unwrap_or(&self.voice);
        let voice = voices::find(voice).ok_or_else(|| TtsError::UnsupportedVoice(voice.into()))?;
        let audio = self
            .runtime
            .block_on(self.client.synthesize(&request.text, voice, cancelled))
            .map_err(|error| match error {
                TaskError::Connection => TtsError::RemoteConnection,
                TaskError::Timeout => TtsError::RemoteTimeout,
                TaskError::Cancelled => TtsError::Failed,
                TaskError::Rejected | TaskError::InvalidResponse => TtsError::RemoteTask,
            })?;
        if cancelled.load(Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        on_pcm(decode_mp3(audio)?)
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::tts::TtsSelection;

    /// Times five distinct syntheses through a retained worker against the live service.
    #[test]
    #[ignore = "calls the live ChillAudio task service"]
    fn live_worker_synthesizes_pcm() {
        let provider =
            ChillAudioTaskTtsProvider::new(serde_json::from_value(serde_json::json!({})).unwrap());
        let mut worker = provider.open_worker().unwrap();
        for run in 1..=5 {
            // Distinct text per run and process, so no run is served from a cached result.
            let request = TtsSynthesisRequest {
                text: format!(
                    "Đây là lượt kiểm tra số {run} của tiến trình {}.",
                    std::process::id()
                ),
                selection: TtsSelection::Default,
            };
            let started = std::time::Instant::now();
            let mut samples = 0;
            worker
                .synthesize(&request, &AtomicBool::new(false), &mut |pcm| {
                    samples += pcm.samples().len();
                    Ok(())
                })
                .unwrap_or_else(|error| panic!("run {run}: {error:?}"));
            eprintln!("tts {:?}: {samples} samples", started.elapsed());
            assert!(samples > 0);
        }
    }
}
