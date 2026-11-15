use std::{collections::BTreeMap, path::Path, path::PathBuf};

use crate::{
    audio::PcmF32Mono,
    config::ZeroTtsDeliveryMode,
    providers::tts::{
        TtsDiagnosticRequest, TtsError, TtsProvider, TtsSelection, TtsSynthesisRequest, TtsWorker,
    },
};

use super::super::file_delivery;

pub(super) struct ConfiguredZeroTts {
    #[allow(dead_code)]
    contract: crate::providers::tts::zerotts_onnx::ZeroTtsContract,
    delivery_mode: ZeroTtsDeliveryMode,
}

pub(super) struct ZeroTtsArtifacts<'a> {
    pub(super) config: &'a Path,
    pub(super) tokenizer: &'a Path,
    pub(super) voices_index: &'a Path,
    pub(super) voices: BTreeMap<String, PathBuf>,
    pub(super) text_encoder: &'a Path,
    pub(super) prefix_step: &'a Path,
    pub(super) local_frame_decode: &'a Path,
    pub(super) codec_decode_full: &'a Path,
    pub(super) codec_decode_step: &'a Path,
    pub(super) codec_shared_data: &'a Path,
    pub(super) codec_metadata: &'a Path,
    pub(super) silence_frame: &'a Path,
}

impl ConfiguredZeroTts {
    pub(super) fn load(
        artifacts: ZeroTtsArtifacts<'_>,
        runtime_library: &Path,
        num_threads: i32,
        delivery_mode: ZeroTtsDeliveryMode,
    ) -> Result<Self, TtsError> {
        let contract =
            crate::providers::tts::zerotts_onnx::ZeroTtsContract::load_engine_with_voices(
                artifacts.config,
                artifacts.tokenizer,
                artifacts.voices_index,
                artifacts.voices,
                artifacts.text_encoder,
                artifacts.prefix_step,
                artifacts.local_frame_decode,
                artifacts.codec_decode_full,
                artifacts.codec_decode_step,
                artifacts.codec_shared_data,
                artifacts.codec_metadata,
                artifacts.silence_frame,
                runtime_library,
                num_threads,
            )?;
        // Readiness executes on each retained worker, avoiding temporary native engines.
        Ok(Self {
            contract,
            delivery_mode,
        })
    }
}

impl TtsProvider for ConfiguredZeroTts {
    fn adapter(&self) -> &'static str {
        "zerotts_onnx"
    }

    fn segment_prebuffer_limit(&self) -> Option<std::time::Duration> {
        // The worker caps speech at 256 × 80 ms, plus the 320 ms inter-segment gap.
        (self.delivery_mode == ZeroTtsDeliveryMode::Stream)
            .then_some(std::time::Duration::from_secs(21))
    }

    fn validate_diagnostic(&self, request: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        let voice = request
            .voice
            .as_deref()
            .ok_or(TtsError::InvalidDiagnosticResponse)?;
        let language = request
            .language
            .as_deref()
            .ok_or(TtsError::InvalidDiagnosticResponse)?;
        if language != "vi-VN" {
            return Err(TtsError::UnsupportedLanguage(language.into()));
        }
        self.contract.voice(voice).map(|_| ())
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        let delivery = match self.delivery_mode {
            ZeroTtsDeliveryMode::Stream => ZeroTtsNativeDelivery::Stream(Box::new(
                crate::providers::tts::zerotts_onnx::ZeroTtsPcmStream::new(&self.contract)?,
            )),
            ZeroTtsDeliveryMode::File => ZeroTtsNativeDelivery::File(Box::new(
                crate::providers::tts::zerotts_onnx::ZeroTtsFullPcm::new(&self.contract)?,
            )),
        };
        Ok(Box::new(ZeroTtsNativeWorker {
            contract: self.contract.clone(),
            delivery,
        }))
    }
}

struct ZeroTtsNativeWorker {
    contract: crate::providers::tts::zerotts_onnx::ZeroTtsContract,
    delivery: ZeroTtsNativeDelivery,
}

enum ZeroTtsNativeDelivery {
    Stream(Box<crate::providers::tts::zerotts_onnx::ZeroTtsPcmStream>),
    File(Box<crate::providers::tts::zerotts_onnx::ZeroTtsFullPcm>),
}

impl TtsWorker for ZeroTtsNativeWorker {
    fn warmup(&mut self) -> Result<(), TtsError> {
        // Readiness only needs every hot-path graph to have executed once: sessions loaded, ORT
        // allocator warm, the codec able to emit finite PCM. Decoding a whole utterance per runtime
        // materialization is a qualification gate, not a startup cost. The readiness voice comes
        // from the shared registry, so warming never depends on any one provider's binding.
        let voice = self.contract.readiness_voice()?;
        let report = match &mut self.delivery {
            ZeroTtsNativeDelivery::Stream(stream) => stream.warmup(&voice)?,
            ZeroTtsNativeDelivery::File(full) => full.warmup(&voice)?,
        };
        tracing::debug!(
            autoregressive_frames = report.autoregressive_frames,
            codec_decodes = report.codec_decodes,
            pcm_samples = report.pcm_samples,
            "ZeroTTS bounded warmup completed"
        );
        self.reset()
    }

    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        let voice = match &request.selection {
            TtsSelection::Default => self.contract.readiness_voice()?,
            TtsSelection::Voice { voice, language } => {
                if language != "vi-VN" {
                    return Err(TtsError::UnsupportedLanguage(language.clone()));
                }
                self.contract.voice(voice)?
            }
        };
        match &mut self.delivery {
            ZeroTtsNativeDelivery::Stream(stream) => {
                stream.synthesize_with_voice(&request.text, 256, &voice, &mut |pcm| {
                    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        return Err(TtsError::Failed);
                    }
                    on_pcm(pcm)
                })
            }
            ZeroTtsNativeDelivery::File(full) => {
                let pcm = full.synthesize_with_voice(&request.text, 256, cancelled, &voice)?;
                file_delivery::deliver_via_temporary_wav(pcm, cancelled, on_pcm)
            }
        }
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        match &mut self.delivery {
            ZeroTtsNativeDelivery::Stream(stream) => stream.reset(),
            ZeroTtsNativeDelivery::File(full) => {
                full.reset();
                Ok(())
            }
        }
    }
}
