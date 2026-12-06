//! Request/payload types shared by the media tools and `CatalogMediaBackend`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::asr::audio_io::WavHeaderInfo;
use super::image::extract_svg_root_dimensions;
use super::{DEFAULT_PNG_HEIGHT, DEFAULT_PNG_WIDTH, DEFAULT_SVG_HEIGHT, DEFAULT_SVG_WIDTH};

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

// ---- Video ----

/// Kết quả đối soát một bản ghi `tool_operations` đang ở trạng thái `submitting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmittingReconciliation {
    /// Đọc được `/chat/history` của `remote_session_id`: trả tổng số `message.user` hiện có.
    RemoteUserTurns(u32),
    /// Không đọc được history hoặc provider không hỗ trợ đối soát.
    Unreadable,
}

/// Ngữ cảnh điều phối truyền xuống các backend media (`image_create`, `video_create`),
/// bao gồm tín hiệu hủy hợp tác / shutdown và trạng thái `tool_operations` bền vững.
#[derive(Clone, Default)]
pub struct MediaCallContext {
    pub cancel: orchestrator_agent_rs::CancelSignal,
    pub operation: Option<orchestrator_agent_rs::ToolOperation>,
    pub journal: Option<Arc<dyn super::video::VideoOperationJournal>>,
}

impl std::fmt::Debug for MediaCallContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaCallContext")
            .field("cancel", &self.cancel)
            .field("operation", &self.operation)
            .field("has_journal", &self.journal.is_some())
            .finish()
    }
}

/// Lỗi có cấu trúc từ [`VideoGeneratorBackend`] để giữ nguyên mã lỗi gốc (`VIDEO_GENERATION_TIMEOUT`,
/// `PROVIDER_RATE_LIMITED`, v.v.) lên tới `ToolError`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaBackendError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl MediaBackendError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
        }
    }
}

impl From<String> for MediaBackendError {
    fn from(message: String) -> Self {
        Self::new("VIDEO_GENERATION_FAILED", message, false)
    }
}

impl From<&str> for MediaBackendError {
    fn from(message: &str) -> Self {
        Self::new("VIDEO_GENERATION_FAILED", message.to_string(), false)
    }
}

impl std::fmt::Display for MediaBackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// Yêu cầu sinh video gửi tới [`VideoGeneratorBackend`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoGenerationRequest {
    pub prompt: String,
    pub title: Option<String>,
    pub filename: String,
    pub width: u32,
    pub height: u32,
    pub duration_secs: u32,
    #[serde(default)]
    pub first_frame: Option<ReferenceImageInput>,
    /// Khoá liên tục theo job (root session id của lần gọi tool). Backend dùng khoá này để giữ
    /// một session phía provider cho mọi lần `video_create` trong cùng một job.
    #[serde(default)]
    pub continuation_key: Option<String>,
}

impl VideoGenerationRequest {
    /// Trả về kích thước hiệu lực `(width, height)` đã chuẩn hóa trong khoảng `16..=2048`
    /// (mặc định `640x360` khi `width == 0` hoặc `height == 0`).
    pub fn effective_dimensions(&self) -> (u32, u32) {
        let width = if self.width == 0 {
            super::video::DEFAULT_VIDEO_WIDTH
        } else {
            self.width
        }
        .clamp(16, 2048);
        let height = if self.height == 0 {
            super::video::DEFAULT_VIDEO_HEIGHT
        } else {
            self.height
        }
        .clamp(16, 2048);
        (width, height)
    }
}

/// Giới hạn thời lượng và số lượng clip theo provider hiện hành của công cụ `video_create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoProviderConstraints {
    /// Nhãn hiển thị của provider/adapter đang kích hoạt (ví dụ: `"Muse Web Gateway (model: muse-video)"`).
    pub provider_label: String,
    /// Thời lượng tối đa (giây) của MỘT video clip đơn lẻ do provider tạo ra.
    pub max_clip_duration_secs: u32,
    /// Số lượng video clip tối đa mà provider có thể sinh ra trong MỘT lần gọi `video_create`.
    pub max_clips_per_call: u32,
    /// Tổng thời lượng tối đa (giây) có thể yêu cầu trong một lần gọi `video_create`.
    pub max_total_duration_secs: u32,
    /// Hướng dẫn điều phối cụ thể cho Agent khi dùng provider này.
    pub provider_guidance: String,
}

impl Default for VideoProviderConstraints {
    fn default() -> Self {
        Self {
            provider_label: "builtin_mp4_renderer".to_string(),
            max_clip_duration_secs: 60,
            max_clips_per_call: 1,
            max_total_duration_secs: 60,
            provider_guidance: "Creates a single MP4 clip up to 60 seconds per call.".to_string(),
        }
    }
}

/// Một phân cảnh video MP4 đơn lẻ do provider trả về.
#[derive(Debug, Clone)]
pub struct GeneratedVideoClip {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub duration_secs: u32,
}

/// Kết quả video sinh ra từ [`VideoGeneratorBackend`].
#[derive(Debug, Clone)]
pub struct GeneratedVideoPayload {
    pub filename: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub duration_secs: u32,
    pub provider: String,
    /// Danh sách toàn bộ các clip phân cảnh (`1..=N`) nếu provider trả về nhiều clip trong 1 lần gọi.
    pub clips: Vec<GeneratedVideoClip>,
    /// Toàn bộ tin nhắn kịch bản/phân cảnh do provider trả về kèm theo video.
    pub provider_message: Option<String>,
}

impl GeneratedVideoPayload {
    /// Tiêu thụ trực tiếp danh sách clip từ payload mà không sao chép lại các bộ đệm MP4 đa-MB.
    pub fn take_effective_clips(&mut self) -> Vec<GeneratedVideoClip> {
        if !self.clips.is_empty() {
            return std::mem::take(&mut self.clips);
        }
        let bytes = std::mem::take(&mut self.bytes);
        let duration_secs =
            super::video::inspect_mp4_duration_secs(&bytes).unwrap_or(self.duration_secs);
        vec![GeneratedVideoClip {
            filename: self.filename.clone(),
            mime_type: self.mime_type.clone(),
            bytes,
            width: self.width,
            height: self.height,
            duration_secs,
        }]
    }
}
