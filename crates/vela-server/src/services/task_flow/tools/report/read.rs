use std::path::PathBuf;
use std::sync::Arc;

use llm_wiki::slugify;
use orchestrator_agent_rs::{
    HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use crate::services::task_flow::tools::host::{host_tool_err, host_tool_outcome};

/// Công cụ `markdown_read`: đọc lại file báo cáo Markdown từ `reports_dir`.
pub struct MarkdownReadTool {
    pub reports_dir: PathBuf,
}

impl MarkdownReadTool {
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
impl HostTool for MarkdownReadTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "markdown_read".to_string(),
            description: "Read back a Markdown report file from the workspace reports/ directory."
                .to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["filename"],
                "properties": {
                    "filename": { "type": "string", "description": "Filename in reports/." }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let filename = args
            .get("filename")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing filename"))?;
        let stem = slugify(filename.trim_end_matches(".md"), 64);
        let safe_name = format!("{}.md", if stem.is_empty() { "report" } else { &stem });
        let full_path = self.reports_dir.join(&safe_name);
        let content = std::fs::read_to_string(&full_path)
            .map_err(|e| host_tool_err("READ_ERROR", e.to_string()))?;

        Ok(host_tool_outcome(
            &ctx,
            content.clone(),
            json!({
                "filename": safe_name,
                "bytes": content.len()
            }),
        ))
    }
}
