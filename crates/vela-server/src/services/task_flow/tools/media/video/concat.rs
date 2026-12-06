//! `video_concat` tool: merges existing MP4 artifacts through a [`VideoConcatBackend`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orchestrator_agent_rs::{
    ArtifactInput, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use super::VIDEO_CONCAT_TIMEOUT;
use super::concat_backend::{
    DefaultVideoConcatBackend, VideoConcatBackend, VideoConcatInputClip, VideoConcatRequest,
};
use super::inspect_mp4_duration_secs;
use crate::services::task_flow::tools::media::{mirror_artifact_to_dir, parse_role};
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

/// Tên công cụ ghép nối các `Task Artifact` video MP4 thành một file MP4 liên tục.
pub(crate) const VIDEO_CONCAT_TOOL: &str = "video_concat";

/// Công cụ `video_concat`: ghép nhiều `Task Artifact` video MP4 thành một file MP4 hoàn chỉnh (`role: "primary"`).
pub struct VideoConcatTool {
    pub backend: Arc<dyn VideoConcatBackend>,
    pub output_dir: Option<PathBuf>,
}

impl VideoConcatTool {
    pub(crate) fn new(backend: Arc<dyn VideoConcatBackend>) -> Self {
        Self {
            backend,
            output_dir: None,
        }
    }

    pub(crate) fn with_default_backend() -> Self {
        Self::new(Arc::new(DefaultVideoConcatBackend))
    }

    pub fn with_output_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.output_dir = Some(dir.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn into_host_tool(self) -> Arc<dyn HostTool> {
        Arc::new(self)
    }
}

impl Default for VideoConcatTool {
    fn default() -> Self {
        Self::with_default_backend()
    }
}

#[async_trait::async_trait]
impl HostTool for VideoConcatTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: VIDEO_CONCAT_TOOL.to_string(),
            description: "Concatenate 2 or more sequential MP4 video clip artifacts (`video_artifact_ids`) in order into a single continuous primary MP4 video artifact. Use `video_concat` when merging user-attached `.mp4` Input Artifacts, combining multiple existing video artifacts, or when `video_create` explicitly reports `requires_concat: true`.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["filename", "video_artifact_ids"],
                "properties": {
                    "filename": {
                        "type": "string",
                        "description": "Output merged MP4 video filename (e.g. 'full-overview.mp4')."
                    },
                    "video_artifact_ids": {
                        "type": "array",
                        "minItems": 2,
                        "maxItems": 24,
                        "items": { "type": "string" },
                        "description": "Ordered list of at least 2 MP4 video Artifact IDs in the current task to concatenate."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional video title or caption for the merged video."
                    },
                    "role": {
                        "type": "string",
                        "enum": ["primary", "intermediate"],
                        "description": "Artifact visibility role for the merged video (default: 'primary')."
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::Mutating,
        }
    }

    fn timeout(&self) -> Option<Duration> {
        Some(VIDEO_CONCAT_TIMEOUT)
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let filename = args
            .get("filename")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing filename"))?;
        let raw_ids = args
            .get("video_artifact_ids")
            .and_then(Value::as_array)
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing video_artifact_ids array"))?;
        if raw_ids.len() < 2 {
            return Err(host_tool_err(
                "INVALID_ARGUMENT",
                "video_artifact_ids must contain at least 2 Artifact IDs",
            ));
        }
        if raw_ids.len() > 24 {
            return Err(host_tool_err(
                "INVALID_ARGUMENT",
                "video_artifact_ids cannot exceed 24 Artifact IDs",
            ));
        }
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string);
        let role = parse_role(args.get("role").and_then(Value::as_str));

        let mut clips = Vec::with_capacity(raw_ids.len());
        let mut source_ids = Vec::with_capacity(raw_ids.len());
        for item in raw_ids {
            let id = item
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    host_tool_err(
                        "INVALID_ARGUMENT",
                        "video_artifact_ids entries must be non-empty strings",
                    )
                })?;
            let reader = ctx.artifacts().open(id).await?;
            let meta = reader.metadata();
            if !meta.mime_type.eq_ignore_ascii_case("video/mp4")
                && !meta.mime_type.to_ascii_lowercase().starts_with("video/")
            {
                return Err(host_tool_err(
                    "UNSUPPORTED_VIDEO_ARTIFACT",
                    format!(
                        "Artifact '{}' has mime_type '{}', expected 'video/mp4'",
                        id, meta.mime_type
                    ),
                ));
            }
            let clip_name = meta.name.clone();
            let bytes = reader
                .read_all()
                .await
                .map_err(|e| host_tool_err("ARTIFACT_INTEGRITY", e.to_string()))?;
            let duration_secs = inspect_mp4_duration_secs(&bytes).unwrap_or(5);
            source_ids.push(id.to_string());
            clips.push(VideoConcatInputClip {
                artifact_id: id.to_string(),
                filename: clip_name,
                bytes,
                duration_secs,
            });
        }

        let req = VideoConcatRequest {
            filename: filename.to_string(),
            title,
            clips,
        };
        let merged = self
            .backend
            .concat_videos(&req)
            .await
            .map_err(|e| host_tool_err("VIDEO_CONCAT_FAILED", e))?;

        let mirrored_path =
            mirror_artifact_to_dir(self.output_dir.as_ref(), &merged.filename, &merged.bytes);

        let artifact = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                &merged.filename,
                &merged.mime_type,
                role,
                merged.bytes,
            ))
            .await?;

        Ok(host_tool_outcome(
            &ctx,
            format!(
                "Concatenated {} video clips into '{}' (id={}, duration_secs={}, bytes={})",
                source_ids.len(),
                artifact.name,
                artifact.id,
                merged.duration_secs,
                artifact.size_bytes
            ),
            json!({
                "artifact_id": artifact.id,
                "artifact_ids": [artifact.id],
                "artifact_kind": "video",
                "filename": artifact.name,
                "mime_type": artifact.mime_type,
                "size_bytes": artifact.size_bytes,
                "sha256": artifact.sha256,
                "duration_secs": merged.duration_secs,
                "clip_count": source_ids.len(),
                "source_artifact_ids": source_ids,
                "path": mirrored_path
            }),
        ))
    }
}
