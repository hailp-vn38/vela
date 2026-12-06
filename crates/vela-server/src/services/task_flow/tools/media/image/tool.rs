//! Tool `image_create`: generate an illustration/diagram (PNG or SVG) as a Task Artifact.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use orchestrator_agent_rs::{
    ArtifactInput, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use super::codecs::resolve_image_references_from_args;
use crate::services::task_flow::agent_settings::CatalogMediaBackend;
use crate::services::task_flow::tools::media::types::ImageGenerationRequest;
use crate::services::task_flow::tools::media::{
    IMAGE_CREATE_TIMEOUT, mirror_artifact_to_dir, parse_role,
};
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

/// Công cụ `image_create`: tạo hình ảnh minh họa / sơ đồ (`image/png` hoặc `image/svg+xml`)
/// và lưu trữ vào `ArtifactStore` của Task.
pub struct ImageCreateTool {
    pub backend: Arc<CatalogMediaBackend>,
    pub output_dir: Option<PathBuf>,
}

impl ImageCreateTool {
    pub fn new(backend: Arc<CatalogMediaBackend>) -> Self {
        Self {
            backend,
            output_dir: None,
        }
    }

    pub fn with_output_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.output_dir = Some(dir.into());
        self
    }
}

#[async_trait::async_trait]
impl HostTool for ImageCreateTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "image_create".to_string(),
            description: "Generate an illustration image or diagram (PNG or SVG) and publish it as a Task Artifact.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["filename", "prompt"],
                "properties": {
                    "filename": {
                        "type": "string",
                        "description": "Output image filename (e.g. 'architecture-diagram.svg' or 'cover-banner.png')."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Detailed visual prompt or description of the image/diagram to generate."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional heading/caption displayed on the visual card or diagram."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["png", "svg"],
                        "description": "Image format: 'png' (raster PNG) or 'svg' (vector diagram). Defaults to extension or 'png'."
                    },
                    "width": {
                        "type": "integer",
                        "description": "Optional image width in pixels (16..=2048). Agent may set custom width or omit to use format default (1024 for PNG, 1200 for SVG)."
                    },
                    "height": {
                        "type": "integer",
                        "description": "Optional image height in pixels (16..=2048). Agent may set custom height or omit to use format default (1024 for PNG, 675 for SVG)."
                    },
                    "svg_content": {
                        "type": "string",
                        "description": "Optional raw SVG markup (<svg ...>...</svg>) when authoring custom vector diagrams."
                    },
                    "reference_artifact_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "maxItems": 4,
                        "description": "Optional list of up to 4 image Artifact IDs in the current task to use as visual references."
                    },
                    "reference_images": {
                        "type": "array",
                        "items": { "type": "string" },
                        "maxItems": 4,
                        "description": "Optional list of up to 4 reference images as data:image/...;base64,... strings."
                    },
                    "transparent_background": {
                        "type": "boolean",
                        "description": "Optional flag to request an isolated subject with a transparent PNG background."
                    },
                    "role": {
                        "type": "string",
                        "enum": ["primary", "intermediate"],
                        "description": "Artifact visibility role (default: 'primary')."
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::Mutating,
        }
    }

    fn timeout(&self) -> Option<Duration> {
        Some(IMAGE_CREATE_TIMEOUT)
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
        let svg_content = args
            .get("svg_content")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let inferred_fmt =
            if filename.trim().to_ascii_lowercase().ends_with(".svg") || svg_content.is_some() {
                "svg"
            } else {
                "png"
            };
        let format = args
            .get("format")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(inferred_fmt)
            .to_ascii_lowercase();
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
        let transparent_background = args
            .get("transparent_background")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let role = parse_role(args.get("role").and_then(Value::as_str));
        let reference_images = resolve_image_references_from_args(Some(&ctx), &args).await?;

        let mut req = ImageGenerationRequest {
            prompt: prompt.to_string(),
            title,
            filename: filename.to_string(),
            format,
            width: raw_width,
            height: raw_height,
            svg_content,
            reference_images,
            transparent_background,
        };
        let (width, height) = req.effective_dimensions();
        req.width = width;
        req.height = height;

        let generated = tokio::select! {
            result = self.backend.generate_image(&req, ctx.cancel_signal()) => {
                result.map_err(|e| host_tool_err("IMAGE_GENERATION_FAILED", e))?
            }
            () = ctx.cancel_token().cancelled() => {
                return Err(host_tool_err(
                    "CANCELLED",
                    "image generation was cancelled before the provider finished",
                ));
            }
        };

        let mirrored_path = mirror_artifact_to_dir(
            self.output_dir.as_ref(),
            &generated.filename,
            &generated.bytes,
        );

        let artifact = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                &generated.filename,
                &generated.mime_type,
                role,
                generated.bytes,
            ))
            .await?;

        Ok(host_tool_outcome(
            &ctx,
            format!(
                "Created image artifact '{}' (id={}, mime={}, width={}, height={}, provider={}, bytes={})",
                artifact.name,
                artifact.id,
                artifact.mime_type,
                generated.width,
                generated.height,
                generated.provider,
                artifact.size_bytes
            ),
            json!({
                "artifact_id": artifact.id,
                "artifact_ids": [artifact.id],
                "artifact_kind": "image",
                "filename": artifact.name,
                "mime_type": artifact.mime_type,
                "size_bytes": artifact.size_bytes,
                "sha256": artifact.sha256,
                "width": generated.width,
                "height": generated.height,
                "provider": generated.provider,
                "path": mirrored_path
            }),
        ))
    }
}
