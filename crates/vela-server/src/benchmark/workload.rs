pub const TTS_WORKLOAD_VERSION: &str = "tts-vi-v1";
pub(crate) const TTS_WORKLOAD: &str =
    "Xin chào, đây là bài kiểm tra hiệu năng tổng hợp giọng nói tiếng Việt.";
use crate::providers::llm::LlmRequest;

/// One validated input passed to a provider benchmark probe.
pub(super) struct WorkloadItem {
    pub id: String,
    pub input: WorkloadInput,
}
pub(super) enum WorkloadInput {
    TtsBuiltin,
    Asr(Vec<f32>),
    Vad(Vec<f32>),
    Llm(LlmRequest),
}
