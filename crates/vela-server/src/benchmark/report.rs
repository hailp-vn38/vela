use serde::Serialize;

pub use super::stats::MetricSummary;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TtsBenchmarkMode {
    Provider,
    Delivery,
}
impl TtsBenchmarkMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "provider" => Some(Self::Provider),
            "delivery" => Some(Self::Delivery),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TtsRunMetrics {
    #[serde(skip)]
    pub mode: TtsBenchmarkMode,
    pub processing_ms: f64,
    pub pcm_chunks: u64,
    pub provider_samples: u64,
    pub provider_audio_duration_ms: f64,
    pub ttfa_ms: Option<f64>,
    pub first_packet_ms: Option<f64>,
    pub synthesis_with_delivery_ms: Option<f64>,
    pub delivery_total_ms: Option<f64>,
    pub packet_count: Option<u64>,
    pub opus_bytes: Option<u64>,
    pub delivery_audio_duration_ms: Option<u64>,
    pub rtf: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct AsrRunMetrics {
    #[serde(skip_serializing)]
    pub feed: super::provider::asr::AsrFeedMode,
    pub session_open_ms: f64,
    pub first_partial_compute_ms: Option<f64>,
    pub first_partial_wall_ms: Option<f64>,
    pub finish_ms: f64,
    pub compute_total_ms: f64,
    pub wall_total_ms: f64,
    pub audio_duration_ms: f64,
    pub partial_count: usize,
    pub final_text_chars: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct VadRunMetrics {
    pub session_open_ms: f64,
    pub frame_latencies_us: Vec<f64>,
    pub frames_per_second: f64,
    pub compute_rtf: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct LlmRunMetrics {
    pub ttft_ms: Option<f64>,
    pub total_ms: f64,
    pub text_delta_count: usize,
    pub output_chars: usize,
    pub tool_call_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum TargetMetrics {
    TtsProvider(TtsProviderMetrics),
    TtsDelivery(TtsDeliveryMetrics),
    Asr(AsrMetrics),
    Vad(VadMetrics),
    Llm(LlmMetrics),
}
#[derive(Clone, Debug, Serialize)]
pub struct TtsProviderMetrics {
    pub processing_ms: Option<MetricSummary>,
    pub pcm_chunks: Option<MetricSummary>,
    pub provider_samples: Option<MetricSummary>,
    pub provider_audio_duration_ms: Option<MetricSummary>,
    pub rtf: Option<MetricSummary>,
    pub ttfa_ms: Option<MetricSummary>,
}
#[derive(Clone, Debug, Serialize)]
pub struct TtsDeliveryMetrics {
    pub processing_ms: Option<MetricSummary>,
    pub pcm_chunks: Option<MetricSummary>,
    pub provider_samples: Option<MetricSummary>,
    pub provider_audio_duration_ms: Option<MetricSummary>,
    pub rtf: Option<MetricSummary>,
    pub first_packet_ms: Option<MetricSummary>,
    pub synthesis_with_delivery_ms: Option<MetricSummary>,
    pub delivery_total_ms: Option<MetricSummary>,
    pub packet_count: Option<MetricSummary>,
    pub opus_bytes: Option<MetricSummary>,
    pub delivery_audio_duration_ms: Option<MetricSummary>,
}
#[derive(Clone, Debug, Serialize)]
pub struct AsrMetrics {
    pub feed: super::provider::asr::AsrFeedMode,
    pub session_open_ms: Option<MetricSummary>,
    pub first_partial_compute_ms: Option<MetricSummary>,
    pub first_partial_wall_ms: Option<MetricSummary>,
    pub finish_ms: Option<MetricSummary>,
    pub compute_total_ms: Option<MetricSummary>,
    pub wall_total_ms: Option<MetricSummary>,
    pub audio_duration_ms: Option<MetricSummary>,
    pub partial_count: Option<MetricSummary>,
    pub final_text_chars: Option<MetricSummary>,
    pub compute_rtf: Option<MetricSummary>,
}
#[derive(Clone, Debug, Serialize)]
pub struct VadMetrics {
    pub session_open_ms: Option<MetricSummary>,
    pub frame_latency_us: Option<MetricSummary>,
    pub frames_per_second: Option<MetricSummary>,
    pub compute_rtf: Option<MetricSummary>,
}
#[derive(Clone, Debug, Serialize)]
pub struct LlmMetrics {
    pub ttft_ms: Option<MetricSummary>,
    pub total_ms: Option<MetricSummary>,
    pub text_delta_count: Option<MetricSummary>,
    pub output_chars: Option<MetricSummary>,
    pub tool_call_count: Option<MetricSummary>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ColdMetrics {
    pub model_preparation_ms: f64,
    pub provider_build_and_readiness_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_open_ms: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub status: &'static str,
    pub target: String,
    pub workload_version: String,
    pub adapter: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_identity: Option<String>,
    pub warmup_runs: usize,
    pub runs: usize,
    pub cold: ColdMetrics,
    pub metrics: TargetMetrics,
    pub samples: Vec<serde_json::Value>,
    pub overall_elapsed_ms: f64,
}

#[derive(Serialize)]
pub(super) struct FailureReport {
    pub schema_version: u8,
    pub status: &'static str,
    pub target: String,
    pub error_category: super::BenchmarkErrorCategory,
}
