//! Video generation seam (`VideoGeneratorBackend`), the offline default backend and filename helper.
//!
//! The trait stays server-owned so tests can plug scripted backends into `video_create`;
//! production uses `CatalogMediaBackend` (see `agent_settings/media_backend.rs`).

use llm_wiki::slugify;

use super::mp4::encode_minimal_mp4;
use crate::services::task_flow::tools::media::types::{
    GeneratedVideoPayload, MediaBackendError, MediaCallContext, SubmittingReconciliation,
    VideoGenerationRequest, VideoProviderConstraints,
};

/// Chuẩn hóa tên file gốc của video (cắt hậu tố `.mp4`/`.webm`/`.mov` và `slugify` tối đa 64 ký tự).
pub fn normalize_video_stem(filename: &str, fallback: &str) -> String {
    let stem = slugify(
        filename
            .trim_end_matches(".mp4")
            .trim_end_matches(".webm")
            .trim_end_matches(".mov"),
        64,
    );
    if stem.is_empty() {
        fallback.to_string()
    } else {
        stem
    }
}

/// Trait mở rộng cho phép Host cắm bất kỳ engine tạo video nào (dịch vụ tạo video từ xa, bộ kết xuất cục bộ, hoặc backend kịch bản trong test).
#[async_trait::async_trait]
pub trait VideoGeneratorBackend: Send + Sync {
    fn video_constraints(&self) -> VideoProviderConstraints {
        VideoProviderConstraints::default()
    }

    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError>;

    /// Đối soát trạng thái `submitting` sau khi tiến trình khởi động lại.
    async fn reconcile_submitting(
        &self,
        _req: &VideoGenerationRequest,
        _op: &orchestrator_agent_rs::ToolOperation,
        _ctx: &MediaCallContext,
    ) -> SubmittingReconciliation {
        SubmittingReconciliation::Unreadable
    }

    /// Tiếp tục theo dõi/chạy lô tiếp theo của một operation đã sang `running`.
    async fn resume_video(
        &self,
        _req: &VideoGenerationRequest,
        _op: &orchestrator_agent_rs::ToolOperation,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        Err(MediaBackendError::new(
            "TOOL_OUTCOME_UNKNOWN",
            "video provider does not support resuming an in-flight operation",
            false,
        ))
    }

    /// Tải lại các tệp video khi operation đã sang `downloading` trước lúc crash.
    async fn download_video(
        &self,
        req: &VideoGenerationRequest,
        op: &orchestrator_agent_rs::ToolOperation,
        ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.resume_video(req, op, ctx).await
    }
}

/// Backend tạo video mặc định tự chủ: kết xuất container ISO BMFF / MP4 (`video/mp4`) hợp lệ
/// mang metadata `ftypisom` + `moov/mvhd` + `mdat` để kiểm thử và chạy offline không cần GPU rời.
#[derive(Debug, Clone, Default)]
pub struct DefaultVideoGeneratorBackend;

#[async_trait::async_trait]
impl VideoGeneratorBackend for DefaultVideoGeneratorBackend {
    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        let (width, height) = req.effective_dimensions();
        let duration_secs = req.duration_secs.clamp(1, 60);
        let mp4_bytes = encode_minimal_mp4(&req.prompt, width, height, duration_secs);
        let safe_name = format!("{}.mp4", normalize_video_stem(&req.filename, "video"));
        Ok(GeneratedVideoPayload {
            filename: safe_name,
            mime_type: "video/mp4".to_string(),
            bytes: mp4_bytes,
            width,
            height,
            duration_secs,
            provider: "builtin_mp4_renderer".to_string(),
            clips: Vec::new(),
            provider_message: None,
        })
    }
}
