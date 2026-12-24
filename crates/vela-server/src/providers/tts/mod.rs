//! TTS provider boundary.

mod onnx_factory;
mod rules;
pub use rules::TtsAdapterRules;

use crate::audio::PcmF32Mono;
use std::sync::atomic::AtomicBool;
use thiserror::Error;

pub mod bambu;
pub(crate) mod chillaudio;
pub(crate) mod chillaudio_task;
pub mod edge_tts;
mod file_delivery;
mod kokoro_common;
pub mod kokoro_vi;
pub mod kokoro_vi_lite;
#[cfg(feature = "qualification-providers")]
pub mod qualification_tts;
pub mod vieneu;
pub mod vifasttts;
pub mod voice_catalog;
pub mod zerotts;
pub(crate) use chillaudio::ChillAudioWsProvider;
pub(crate) use edge_tts::EdgeTtsProvider;
/// Compatibility exports for native ZeroTTS tooling.
pub mod zerotts_onnx {
    pub use super::zerotts::runtime::{
        WarmupReport, ZeroTtsContract, ZeroTtsFullPcm, ZeroTtsPcmStream, normalize_text,
        session_constructions,
    };
}

/// Terminal output produced by startup-only ZeroTTS warmup.
#[derive(Debug, Clone, PartialEq)]
pub struct WarmupPcm {
    sample_rate: u32,
    channels: u8,
    samples: Vec<f32>,
}

impl WarmupPcm {
    pub fn new(sample_rate: u32, channels: u8, samples: Vec<f32>) -> Self {
        Self {
            sample_rate,
            channels,
            samples,
        }
    }
}

/// Keeps the startup boundary explicit until the native ZeroTTS runtime is added.
pub fn validate_warmup_pcm(pcm: WarmupPcm) -> Result<(), TtsError> {
    if pcm.sample_rate != 48_000 || pcm.channels != 1 {
        return Err(TtsError::InvalidWarmupPcm);
    }
    if pcm.samples.is_empty() || pcm.samples.iter().any(|sample| !sample.is_finite()) {
        return Err(TtsError::InvalidWarmupPcm);
    }
    Ok(())
}

pub trait TtsProvider: Send + Sync {
    fn adapter(&self) -> &'static str;

    /// Optional model identifier within the adapter family (e.g. `"vieneu_v3_turbo_fp32"` vs `"vieneu_v3_nano_fp32"`).
    fn model_id(&self) -> Option<&str> {
        None
    }

    /// Stage complete segments before playback when inference can run below realtime.
    /// PCM still streams through the worker; this duration bounds staged audio.
    fn segment_prebuffer_limit(&self) -> Option<std::time::Duration> {
        None
    }
    fn validate_diagnostic(&self, request: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        if request.voice.is_some() || request.language.is_some() {
            Err(TtsError::DiagnosticOverrideUnsupported)
        } else {
            Ok(())
        }
    }

    /// Opens mutable state retained by one runtime worker thread.
    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError>;
}

/// Mutable native state owned by one long-lived worker thread.
pub trait TtsWorker: Send {
    /// Native adapters validate inference on the worker retained in the pool. Remote/stateless
    /// workers intentionally perform no network request here. Warmup must reset operation state.
    fn warmup(&mut self) -> Result<(), TtsError> {
        Ok(())
    }

    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError>;
    fn reset(&mut self) -> Result<(), TtsError>;

    fn synthesize_diagnostic(
        &mut self,
        request: &TtsSynthesisRequest,
        _: &TtsDiagnosticRequest,
        cancelled: &AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.synthesize(request, cancelled, on_pcm)
    }
}

/// Bounded PCM validation on the retained worker, followed by an acknowledged independent-
/// operation reset. No warmup audio becomes user delivery or cross-segment state.
pub(crate) fn warmup_retained_worker(
    worker: &mut dyn TtsWorker,
    text: &str,
    sample_rate: u32,
) -> Result<(), TtsError> {
    let cancelled = AtomicBool::new(false);
    let request = TtsSynthesisRequest {
        text: text.into(),
        selection: TtsSelection::Default,
    };
    let mut samples = 0usize;
    worker.synthesize(&request, &cancelled, &mut |pcm| {
        if pcm.sample_rate_hz() != sample_rate
            || pcm.samples().iter().any(|sample| !sample.is_finite())
        {
            return Err(TtsError::Failed);
        }
        samples = samples
            .checked_add(pcm.samples().len())
            .ok_or(TtsError::Failed)?;
        if samples > sample_rate as usize * 30 {
            return Err(TtsError::Failed);
        }
        Ok(())
    })?;
    if samples == 0 {
        return Err(TtsError::Failed);
    }
    worker.reset()
}

/// Voice/language selection pinned to a logical provider view and every queued operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TtsSelection {
    /// Use the adapter's default voice and language.
    Default,
    Voice {
        voice: String,
        language: String,
    },
}

impl TtsSelection {
    pub fn voice(&self) -> Option<&str> {
        match self {
            Self::Default => None,
            Self::Voice { voice, .. } => Some(voice),
        }
    }

    pub fn language(&self) -> Option<&str> {
        match self {
            Self::Default => None,
            Self::Voice { language, .. } => Some(language),
        }
    }
}

/// Fully resolved work sent to a retained TTS worker. It never contains optional selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsSynthesisRequest {
    pub text: String,
    pub selection: TtsSelection,
}

/// A typed, temporary TTS selection. It never represents desired configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsDiagnosticRequest {
    pub text: String,
    pub voice: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Error)]
pub enum TtsError {
    #[error("TTS synthesis failed")]
    Failed,
    #[error("ZeroTTS warmup must produce finite, non-empty 48 kHz mono PCM")]
    InvalidWarmupPcm,
    #[error("ZeroTTS contract is incompatible: {0}")]
    IncompatibleContract(String),
    #[error("TTS temporary audio file failed: {0}")]
    TemporaryAudio(String),
    #[error("TTS remote connection failed")]
    RemoteConnection,
    #[error("TTS remote task failed")]
    RemoteTask,
    #[error("TTS remote timeout")]
    RemoteTimeout,
    #[error("TTS audio decode failed")]
    AudioDecode,
    #[error("TTS diagnostic override is not available in the loaded runtime")]
    DiagnosticOverrideUnsupported,
    #[error("TTS diagnostic response is invalid")]
    InvalidDiagnosticResponse,
    #[error("TTS does not support voice {0}")]
    UnsupportedVoice(String),
    #[error("TTS does not support language {0}")]
    UnsupportedLanguage(String),
    #[error("TTS stream binding does not match its logical runtime")]
    BindingMismatch,
}

pub struct UnavailableTts;

impl TtsProvider for UnavailableTts {
    fn adapter(&self) -> &'static str {
        "unavailable"
    }
    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        Ok(Box::new(UnavailableTts))
    }
}

impl TtsWorker for UnavailableTts {
    fn synthesize(
        &mut self,
        _: &TtsSynthesisRequest,
        _: &AtomicBool,
        _: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        Err(TtsError::Failed)
    }
    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/tts_worker.rs"
    ));
}
