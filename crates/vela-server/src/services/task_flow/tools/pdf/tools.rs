use std::path::PathBuf;
use std::sync::Arc;

use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde_json::{Value, json};

use super::super::host_new::{host_tool_err, host_tool_outcome};
use super::super::sources::{
    identity::{
        SaveSourceOutcome, existing_source_tool_outcome, scoped_path, source_docid,
        source_line_count,
    },
    preview::clip_transcript,
};
use super::SharedPdfState;

const READONLY_PDF_MAX_CHARS: usize = 32_000;

/// Công cụ `anydoc_inspect_pdf`: chuyển đổi tài liệu PDF/Office sang Markdown bằng `anydoc`
/// ở chế độ `ReadOnly` và trả về tiêu đề, mục lục đề mục cùng toàn bộ nội dung Markdown để tóm tắt/hỏi đáp.
pub struct AnydocInspectPdfTool {
    pub state: Arc<SharedPdfState>,
}

#[async_trait::async_trait]
impl HostTool for AnydocInspectPdfTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "anydoc_inspect_pdf".into(),
            description: "Read-only tool: convert input PDF/document file(s) to GitHub-Flavored Markdown using `anydoc` and return `doc_index`, `file_name`, `file_stem`, `inferred_title`, `outline_headings`, character/line counts, and the extracted Markdown content for summarization or Q&A. Does NOT write to `sources/`. (To save a PDF into `sources/` when explicitly requested, call `add_to_sources` with `pdf_doc_index` or `pdf_path`).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pdf_path": {
                        "type": "string",
                        "description": "Optional path to a PDF file on disk to inspect."
                    },
                    "doc_index": {
                        "type": "integer",
                        "description": "Optional 1-based document index to inspect (omit to inspect all loaded PDF files)."
                    }
                }
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let filter_idx = args
            .get("doc_index")
            .and_then(Value::as_u64)
            .filter(|&n| n > 0)
            .map(|n| n as usize);
        let extra_path = args
            .get("pdf_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        ctx.progress("Đang trích xuất Markdown từ PDF bằng anydoc...");
        let state = self.state.clone();
        let docs = tokio::task::spawn_blocking(move || state.ensure_converted(extra_path))
            .await
            .map_err(|e| host_tool_err("INTERNAL", e.to_string()))??;

        let mut out = String::new();
        for doc in &docs {
            if let Some(target_idx) = filter_idx {
                if doc.index != target_idx {
                    continue;
                }
            }
            let headings_str = if doc.outline_headings.is_empty() {
                "_(Không có heading cấp 1–3)_".to_string()
            } else {
                doc.outline_headings.join("\n  ")
            };
            let content = clip_transcript(&doc.markdown, READONLY_PDF_MAX_CHARS);
            out.push_str(&format!(
                "=== DOCUMENT #{idx} ===\n\
                 - source_path     : {spath}\n\
                 - file_name       : {fname}\n\
                 - file_stem       : {stem}\n\
                 - detected_format : {fmt}\n\
                 - inferred_title  : {title}\n\
                 - char_count      : {chars}\n\
                 - line_count      : {lines}\n\
                 - outline_headings:\n  {headings}\n\
                 --- EXTRACTED MARKDOWN ---\n\
                 {content}\n\
                 --- END MARKDOWN ---\n\n",
                idx = doc.index,
                spath = doc.source_path.display(),
                fname = doc.file_name,
                stem = doc.file_stem,
                fmt = doc.format_name,
                title = doc.inferred_title,
                chars = doc.char_count,
                lines = doc.line_count,
                headings = headings_str,
                content = content
            ));
        }

        if out.is_empty() {
            return Err(host_tool_err(
                "NOT_FOUND",
                format!("Không tìm thấy tài liệu với doc_index={filter_idx:?}"),
            ));
        }

        Ok(host_tool_outcome(&ctx, out, json!({ "count": docs.len() })))
    }
}

/// Công cụ legacy `anydoc_save_to_sources` (đã được hợp nhất vào `add_to_sources` qua tham số `pdf_doc_index` / `pdf_path`).
pub struct AnydocSaveToSourcesTool {
    pub state: Arc<SharedPdfState>,
}

#[async_trait::async_trait]
impl HostTool for AnydocSaveToSourcesTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "anydoc_save_to_sources".into(),
            description: "Save the `anydoc`-converted Markdown of a PDF document into `sources/<topic_folder>/<file_stem>.md` organized by `<domain>/<topic>` with hierarchical tags and trigger Managed Wiki Auto-Flow.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["topic_folder"],
                "properties": {
                    "doc_index": {
                        "type": "integer",
                        "description": "1-based `doc_index` from `anydoc_inspect_pdf` (defaults to 1)."
                    },
                    "file_stem": {
                        "type": "string",
                        "description": "Optional explicit file_stem (defaults to the PDF's `file_stem`)."
                    },
                    "topic_folder": {
                        "type": "string",
                        "description": "Topic folder path inside `sources/` in `kebab-case` (`<domain>/<topic>`, e.g. 'ai-engineering/hybrid-search')."
                    },
                    "title": {
                        "type": "string",
                        "description": "Human-readable document title."
                    },
                    "tags": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Hierarchical topic and domain tags in `kebab-case` (e.g. ['topic/ai-engineering/hybrid-search', 'pdf', 'bm25', 'rrf'])."
                    }
                }
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let requested_idx = args
            .get("doc_index")
            .and_then(Value::as_u64)
            .filter(|&n| n > 0)
            .map(|n| n as usize);
        let requested_stem = args.get("file_stem").and_then(Value::as_str);
        let raw_topic = args
            .get("topic_folder")
            .and_then(Value::as_str)
            .unwrap_or("general/pdf-docs");
        let custom_title = args.get("title").and_then(Value::as_str);
        let user_tags: Vec<String> = args
            .get("tags")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let written = self
            .state
            .save_doc_to_sources(
                requested_idx,
                None,
                requested_stem,
                raw_topic,
                custom_title,
                user_tags,
                false,
            )
            .await?;
        let written = match written {
            SaveSourceOutcome::Written(written) => written,
            SaveSourceOutcome::Existing { found, reason } => {
                return Ok(existing_source_tool_outcome(&ctx, &found, reason));
            }
        };

        ctx.progress(&format!(
            "Đã lưu PDF Markdown vào `{}` (docid: {})",
            written.path,
            source_docid(&written.path)
        ));

        Ok(host_tool_outcome(
            &ctx,
            written.agent_output,
            json!({
                "source_rel_path": scoped_path(&written.path),
                "vault_rel_path": written.path,
                "topic_folder": written.topic_folder,
                "docid": source_docid(&written.path),
                "chars": written.body_char_count,
                "lines": source_line_count(&self.state.engine, &written.path),
                "autoflow_triggered": true
            }),
        ))
    }
}
