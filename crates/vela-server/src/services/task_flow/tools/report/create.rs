use std::path::PathBuf;
use std::sync::Arc;

use orchestrator::{
    ArtifactInput, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};
use wiki::slugify;

use crate::services::task_flow::tools::host::{host_tool_err, host_tool_outcome};

/// Công cụ `markdown_create`: tạo file báo cáo Markdown độc lập trong `reports_dir`.
pub struct MarkdownCreateTool {
    pub reports_dir: PathBuf,
}

impl MarkdownCreateTool {
    pub fn new(reports_dir: impl Into<PathBuf>) -> Self {
        Self {
            reports_dir: reports_dir.into(),
        }
    }

    #[allow(dead_code)] // API tiện ích cho host/test
    pub fn into_host_tool(self) -> Arc<dyn HostTool> {
        Arc::new(self)
    }
}

#[async_trait::async_trait]
impl HostTool for MarkdownCreateTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "markdown_create".to_string(),
            description:
                "Create a standalone Markdown report file in the workspace reports/ directory."
                    .to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["filename", "title", "markdown_body"],
                "properties": {
                    "filename": { "type": "string", "description": "Filename (e.g. 'daily-report.md')." },
                    "title": { "type": "string", "description": "Report title." },
                    "markdown_body": { "type": "string", "description": "Full Markdown report content." }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let filename = args
            .get("filename")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing filename"))?;
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Report");
        let body = args
            .get("markdown_body")
            .and_then(Value::as_str)
            .unwrap_or("");

        let stem = slugify(filename.trim_end_matches(".md"), 64);
        let safe_name = format!("{}.md", if stem.is_empty() { "report" } else { &stem });
        std::fs::create_dir_all(&self.reports_dir)
            .map_err(|e| host_tool_err("IO_ERROR", e.to_string()))?;
        let full_path = self.reports_dir.join(&safe_name);
        let normalized_body =
            crate::services::task_flow::media_links::normalize_media_markdown_links(body.trim());
        let trimmed_body = normalized_body.trim();
        let content = if trimmed_body.starts_with("# ") {
            format!("{trimmed_body}\n")
        } else {
            format!("# {title}\n\n{trimmed_body}\n")
        };
        std::fs::write(&full_path, &content)
            .map_err(|e| host_tool_err("IO_ERROR", e.to_string()))?;

        let artifact = ctx
            .artifacts()
            .put(ArtifactInput::primary_bytes(
                &safe_name,
                "text/markdown; charset=utf-8",
                content.as_bytes().to_vec(),
            ))
            .await?;

        Ok(host_tool_outcome(
            &ctx,
            format!(
                "Saved report to {} (artifact_id={})",
                full_path.display(),
                artifact.id
            ),
            json!({
                "filename": safe_name,
                "path": full_path.display().to_string(),
                "bytes": content.len(),
                "artifact_id": artifact.id,
                "artifact_ids": [artifact.id],
                "artifact_kind": "report",
                "mime_type": artifact.mime_type,
                "sha256": artifact.sha256
            }),
        ))
    }
}
