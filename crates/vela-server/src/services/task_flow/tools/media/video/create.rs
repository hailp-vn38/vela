//! `video_create` tool: validates arguments, dispatches to a [`VideoGeneratorBackend`] and stores
//! the resulting MP4 artifact(s). Multi-clip results are merged through a [`VideoConcatBackend`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orchestrator_agent_rs::{
    HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use super::VIDEO_CREATE_TIMEOUT;
use super::backend::{DefaultVideoGeneratorBackend, VideoGeneratorBackend};
use super::concat_backend::{DefaultVideoConcatBackend, VideoConcatBackend};
use super::operation::{Resolved, resolve_action, run_backend};
use super::output::{VideoSink, store_and_commit};
use crate::services::task_flow::tools::host_tool_err;
use crate::services::task_flow::tools::media::image::codecs::resolve_first_frame_from_args;
use crate::services::task_flow::tools::media::parse_role;
use crate::services::task_flow::tools::media::types::VideoGenerationRequest;

/// Công cụ `video_create`: tạo video minh họa (`video/mp4`) từ prompt
/// và lưu trữ vào `ArtifactStore` của Task. Khi backend trả về nhiều phân cảnh (`clips.len() > 1`),
/// công cụ tự động lưu các clip thành phần ở vai trò `intermediate` và hợp nhất chúng thành một
/// artifact MP4 `primary` hoàn chỉnh qua `concat_backend`.
pub(crate) struct VideoCreateTool {
    pub backend: Arc<dyn VideoGeneratorBackend>,
    pub output_dir: Option<PathBuf>,
    concat_backend: Arc<dyn VideoConcatBackend>,
}

impl VideoCreateTool {
    pub(crate) fn new(backend: Arc<dyn VideoGeneratorBackend>) -> Self {
        Self {
            backend,
            output_dir: None,
            concat_backend: Arc::new(DefaultVideoConcatBackend),
        }
    }

    pub(crate) fn with_output_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.output_dir = Some(dir.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn with_concat_backend(
        mut self,
        concat_backend: Arc<dyn VideoConcatBackend>,
    ) -> Self {
        self.concat_backend = concat_backend;
        self
    }

    #[cfg(test)]
    pub(crate) fn into_host_tool(self) -> Arc<dyn HostTool> {
        Arc::new(self)
    }
}

impl Default for VideoCreateTool {
    fn default() -> Self {
        Self::new(Arc::new(DefaultVideoGeneratorBackend))
    }
}

#[async_trait::async_trait]
impl HostTool for VideoCreateTool {
    fn descriptor(&self) -> ToolDescriptor {
        let c = self.backend.video_constraints();
        let max_total = c.max_total_duration_secs.max(1);
        let max_clip = c.max_clip_duration_secs.max(1);
        let max_clips = c.max_clips_per_call.max(1);

        ToolDescriptor {
            name: "video_create".to_string(),
            description: format!(
                "Generate an illustration or explainer video (MP4) with built-in synchronized audio/voiceover narration and burned-in subtitles directly from `prompt` (do NOT call `tts_synthesize` for video requests). \
                 [Active provider: {label} | max_clip_duration_secs={max_clip}s | max_clips_per_call={max_clips} | max_total_duration_secs={max_total}s. {guidance}]",
                label = c.provider_label,
                guidance = c.provider_guidance,
            ),
            input_schema: json!({
                "type": "object",
                "required": ["filename", "prompt"],
                "properties": {
                    "filename": {
                        "type": "string",
                        "description": "Output video filename (e.g. 'architecture-overview.mp4')."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Detailed visual prompt describing the scenes and motion of the video to generate."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional video title or caption."
                    },
                    "width": {
                        "type": "integer",
                        "description": "Optional video width in pixels (16..=2048, default: 640)."
                    },
                    "height": {
                        "type": "integer",
                        "description": "Optional video height in pixels (16..=2048, default: 360)."
                    },
                    "duration_secs": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": max_total,
                        "description": format!(
                            "Video duration in seconds (1 to {max_total}, default: 4; active provider '{}' generates up to {max_clip}s per single clip and up to {max_clips} clip(s) per call).",
                            c.provider_label
                        )
                    },
                    "first_frame_artifact_id": {
                        "type": "string",
                        "description": "Optional image Artifact ID in the current task to use as the starting frame of the video."
                    },
                    "first_frame_image": {
                        "type": "string",
                        "description": "Optional starting frame image as a data:image/...;base64,... string."
                    },
                    "role": {
                        "type": "string",
                        "enum": ["primary", "intermediate"],
                        "description": "Artifact visibility role for the final video output (default: 'primary'; when multiple clips are returned by the provider, individual clips are stored as 'intermediate' and automatically merged into a single 'primary' MP4 artifact)."
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::Resumable,
        }
    }

    fn timeout(&self) -> Option<Duration> {
        Some(VIDEO_CREATE_TIMEOUT)
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let filename = args
            .get("filename")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing filename"))?;
        let prompt = args
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing prompt"))?;
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string);
        let raw_width = args
            .get("width")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let raw_height = args
            .get("height")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let constraints = self.backend.video_constraints();
        let max_total = constraints.max_total_duration_secs.max(1);
        let duration_secs = args
            .get("duration_secs")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(4)
            .max(1);
        if duration_secs > max_total {
            // Never shorten silently: the agent must know the video it asked for cannot be made.
            return Err(host_tool_err(
                "INVALID_ARGUMENT",
                format!(
                    "duration_secs={duration_secs} exceeds this provider's max_total_duration_secs={max_total}. Split the video at scene boundaries into several video_create calls of at most {max_total}s each, then merge the resulting clips in order with video_concat."
                ),
            ));
        }
        let requested_role = parse_role(args.get("role").and_then(Value::as_str));
        let first_frame = resolve_first_frame_from_args(Some(&ctx), &args).await?;

        let mut req = VideoGenerationRequest {
            prompt: prompt.to_string(),
            title,
            filename: filename.to_string(),
            width: raw_width,
            height: raw_height,
            duration_secs,
            first_frame,
            continuation_key: Some(ctx.scope().root_session_id.clone())
                .filter(|key| !key.trim().is_empty()),
        };
        let (width, height) = req.effective_dimensions();
        req.width = width;
        req.height = height;

        // Cancellation is cooperative: stop waiting for the provider as soon as the job is
        // cancelled instead of holding the run until the provider (or the tool timeout) gives up.
        let request_json_str = json!({
            "prompt": req.prompt,
            "duration_secs": req.duration_secs,
            "filename": req.filename,
            "width": req.width,
            "height": req.height,
        })
        .to_string();

        let action = match resolve_action(
            &ctx,
            self.backend.as_ref(),
            &req,
            &constraints,
            request_json_str,
        )
        .await?
        {
            Resolved::Replay(outcome) => return Ok(outcome),
            Resolved::Dispatch(action) => action,
        };
        let generated = run_backend(&ctx, self.backend.as_ref(), &req, &action).await?;
        let sink = VideoSink {
            output_dir: self.output_dir.as_ref(),
            concat_backend: self.concat_backend.as_ref(),
            requested_role,
        };
        store_and_commit(&ctx, &sink, &req, generated).await
    }
}
