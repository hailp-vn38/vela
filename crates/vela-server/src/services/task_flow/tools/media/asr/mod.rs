pub(crate) mod audio_io;
mod default;
mod tool;

pub(crate) use default::default_transcribe;
pub(crate) use tool::AsrTranscribeTool;

/// Tool name for `asr_transcribe`.
pub(crate) const ASR_TRANSCRIBE_TOOL: &str = "asr_transcribe";

/// Stable error code when an artifact is not a valid `.wav` / `.mp4`.
pub(crate) const CODE_ASR_UNSUPPORTED_AUDIO: &str = "ASR_UNSUPPORTED_AUDIO";
