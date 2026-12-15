//! Request/payload/error types for the video tools and `CatalogMediaBackend`.

use serde::{Deserialize, Serialize};

use super::ReferenceImageInput;

/// Kết quả đối soát một bản ghi `tool_operations` đang ở trạng thái `submitting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmittingReconciliation {
    /// Đọc được `/chat/history` của `remote_session_id`: trả tổng số `message.user` hiện có.
    // Only tests build this now that the Muse chat-history reconcile is gone. Removing it also
    // drops the orchestrator's `user_turns_before` baseline, which is a separate change.
    #[allow(dead_code)]
    RemoteUserTurns(u32),
    /// Không đọc được history hoặc provider không hỗ trợ đối soát.
    Unreadable,
}

/// Ngữ cảnh điều phối truyền xuống các backend media (`image_create`, `video_create`),
/// bao gồm tín hiệu hủy hợp tác / shutdown và trạng thái `tool_operations` bền vững.
#[derive(Clone, Default)]
pub struct MediaCallContext {
    pub cancel: orchestrator::CancelSignal,
    pub operation: Option<orchestrator::ToolOperation>,
}

impl std::fmt::Debug for MediaCallContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaCallContext")
            .field("cancel", &self.cancel)
            .field("operation", &self.operation)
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
            super::super::video::DEFAULT_VIDEO_WIDTH
        } else {
            self.width
        }
        .clamp(16, 2048);
        let height = if self.height == 0 {
            super::super::video::DEFAULT_VIDEO_HEIGHT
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
    /// Nhãn hiển thị của provider/adapter đang kích hoạt (ví dụ: `"Video Gateway (model: video-model)"`).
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
            super::super::video::inspect_mp4_duration_secs(&bytes).unwrap_or(self.duration_secs);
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
