//! Request/payload types for the image, TTS and ASR tools.

use serde::{Deserialize, Serialize};

use super::super::asr::audio_io::WavHeaderInfo;
use super::super::image::extract_svg_root_dimensions;
use super::super::{DEFAULT_PNG_HEIGHT, DEFAULT_PNG_WIDTH, DEFAULT_SVG_HEIGHT, DEFAULT_SVG_WIDTH};

/// Thông tin giọng đọc và giới hạn theo provider hiện hành của công cụ `tts_synthesize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtsProviderConstraints {
    /// Nhãn hiển thị của provider/adapter đang kích hoạt (ví dụ: `"VieNeu Local TTS (model: vieneu_v3_turbo_fp32)"`).
    pub provider_label: String,
    /// Mã giọng mặc định đang được cấu hình trên provider (ví dụ: `"hai_dang"`, `"vi-VN-HoaiMyNeural"`).
    pub default_voice: String,
    /// Danh sách mã giọng Nữ (`female`) được quảng bá cho Subagent trên provider hiện hành.
    pub female_voices: Vec<String>,
    /// Danh sách mã giọng Nam (`male`) được quảng bá cho Subagent trên provider hiện hành.
    pub male_voices: Vec<String>,
    /// Hướng dẫn chọn giọng cụ thể cho Subagent khi gọi `tts_synthesize`.
    pub provider_guidance: String,
}

impl Default for TtsProviderConstraints {
    fn default() -> Self {
        Self {
            provider_label: "builtin_wav_synthesizer".to_string(),
            default_voice: "vi-default".to_string(),
            female_voices: vec!["vi-female".to_string()],
            male_voices: vec!["vi-male".to_string()],
            provider_guidance:
                "Pass a female voice ID for female narration or a male voice ID for male narration."
                    .to_string(),
        }
    }
}

/// Yêu cầu tổng hợp giọng nói (TTS) gửi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsSynthesisRequest {
    pub text: String,
    pub filename: String,
    pub voice: String,
    pub language: String,
    pub speed: f32,
}

/// Kết quả âm thanh sinh ra.
#[derive(Debug, Clone)]
pub struct SynthesizedAudioPayload {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub sample_rate_hz: u32,
    pub duration_ms: u64,
    pub provider: String,
    /// Mã giọng thực tế đã sử dụng để tổng hợp (sau khi phân giải theo provider/giới tính).
    pub voice: String,
}

/// Ảnh tham chiếu đã được xác minh toàn vẹn để chuyển xuống Backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceImageInput {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

/// Yêu cầu sinh hình ảnh gửi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenerationRequest {
    pub prompt: String,
    pub title: Option<String>,
    pub filename: String,
    /// `"png"` hoặc `"svg"` (mặc định `"png"`).
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub svg_content: Option<String>,
    #[serde(default)]
    pub reference_images: Vec<ReferenceImageInput>,
    #[serde(default)]
    pub transparent_background: bool,
}

impl ImageGenerationRequest {
    /// Kiểm tra yêu cầu này có xuất ra định dạng vector SVG (`image/svg+xml`) hay không.
    pub fn is_svg(&self) -> bool {
        self.format.trim().eq_ignore_ascii_case("svg")
            || self
                .svg_content
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    /// Trả về kích thước hiệu lực `(width, height)` đã chuẩn hóa trong khoảng `16..=2048`:
    /// - Nếu `width` / `height` khác `0`, giữ giá trị do Agent chỉ định (clamp `16..=2048`).
    /// - Nếu là SVG có truyền `<svg ...>` đầy đủ trong `svg_content` và `width == 0` hoặc `height == 0`,
    ///   ưu tiên trích xuất kích thước từ thuộc tính `width`/`height` hoặc `viewBox` của thẻ `<svg>` gốc.
    /// - Ngược lại, dùng mặc định theo định dạng (`1200x675` cho SVG, `1024x1024` cho PNG).
    pub fn effective_dimensions(&self) -> (u32, u32) {
        let is_svg = self.is_svg();
        let svg_dims = if is_svg {
            self.svg_content
                .as_deref()
                .and_then(extract_svg_root_dimensions)
        } else {
            None
        };
        let (default_w, default_h) = if is_svg {
            svg_dims.unwrap_or((DEFAULT_SVG_WIDTH, DEFAULT_SVG_HEIGHT))
        } else {
            (DEFAULT_PNG_WIDTH, DEFAULT_PNG_HEIGHT)
        };
        let width = if self.width == 0 {
            default_w
        } else {
            self.width
        }
        .clamp(16, 2048);
        let height = if self.height == 0 {
            default_h
        } else {
            self.height
        }
        .clamp(16, 2048);
        (width, height)
    }
}

/// Kết quả hình ảnh sinh ra.
#[derive(Debug, Clone)]
pub struct GeneratedImagePayload {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub provider: String,
}

/// Yêu cầu phiên âm gửi.
#[derive(Debug, Clone)]
pub struct AsrTranscriptionRequest {
    pub wav_bytes: Vec<u8>,
    pub header: WavHeaderInfo,
    pub language: Option<String>,
}

/// Một phân đoạn phụ đề có mốc thời gian chuẩn (mili-giây) từ đầu file audio/video.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscribedAudioSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Kết quả phiên âm trả về.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscribedAudioPayload {
    pub text: String,
    pub language: Option<String>,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<TranscribedAudioSegment>,
}
