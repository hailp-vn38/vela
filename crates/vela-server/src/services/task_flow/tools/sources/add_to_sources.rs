//! Cổng tiếp nhận nguồn hợp nhất `add_to_sources` (`AddToSourcesTool`) cho mô hình Dual-Flow,
//! hỗ trợ lưu transcript YouTube, tài liệu PDF (`anydoc`) và bản tổng hợp Markdown kèm các cổng
//! kiểm duyệt Provenance, Secret/Prompt-Injection và Minimum Substance.

use std::sync::Arc;

use super::OnSourceSaved;
use super::markdown::{MarkdownSource, stage_markdown};
use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolError, ToolOutcome};
use serde_json::{Value, json};
use wiki::Wiki;

use super::super::host_new::{host_tool_err, host_tool_outcome};
use super::identity::{
    SaveSourceOutcome, existing_source_tool_outcome, scoped_path, source_docid, source_line_count,
};

/// Công cụ `add_to_sources`: lưu bản tổng hợp Markdown vào `sources/<domain>/<topic>/<slug>.md`
/// và báo cho vòng auto-flow sau khi ghi thành công.
///
/// ### Các cổng kiểm duyệt (học từ Javis OS `_promote_sync`):
/// 1. **Provenance Gate (`provenance`)**: Chặn cứng `provenance = "assistant"` (`PROVENANCE_BLOCKED`)
///    để ngăn hiện tượng AI tự suy đoán rồi tự hợp thức hóa thành nguồn tri thức chuẩn.
/// 2. **Secret & Prompt-Injection Gate**: Quét tĩnh `title` và `markdown_body` để chặn khóa bí mật,
///    API token hoặc chỉ thị prompt injection (`CONTENT_POLICY_BLOCKED`).
/// 3. **Minimum Substance Gate**: Từ chối nội dung quá ngắn (`< 20` ký tự thực chất) để tránh kích hoạt
///    Auto-Flow lãng phí token (`INSUFFICIENT_SUBSTANCE`).
/// 4. **Conflict & Open Questions Metadata**: Ghi nhận `target_hint`, `conflict_with` và `open_questions`
///    vào YAML frontmatter + thân bài để `wiki_ingestor` xử lý mâu thuẫn không phá hủy.
pub struct AddToSourcesTool {
    pub engine: Wiki,
    pub on_source_saved: OnSourceSaved,
    pub yt_env: Option<Arc<super::super::youtube::YoutubeCollectorEnv>>,
    pub pdf_state: Option<Arc<super::super::pdf::SharedPdfState>>,
}

impl AddToSourcesTool {
    pub fn new(engine: Wiki, on_source_saved: OnSourceSaved) -> Self {
        Self {
            engine,
            on_source_saved,
            yt_env: None,
            pdf_state: None,
        }
    }

    pub fn with_youtube_env(
        mut self,
        yt_env: Arc<super::super::youtube::YoutubeCollectorEnv>,
    ) -> Self {
        self.yt_env = Some(yt_env);
        self
    }

    pub fn with_pdf_state(mut self, pdf_state: Arc<super::super::pdf::SharedPdfState>) -> Self {
        self.pdf_state = Some(pdf_state);
        self
    }

    pub fn into_host_tool(self) -> Arc<dyn HostTool> {
        Arc::new(self)
    }
}

#[async_trait::async_trait]
impl HostTool for AddToSourcesTool {
    fn descriptor(&self) -> ToolDescriptor {
        super::descriptor::descriptor()
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let raw_topic = args
            .get("topic_folder")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing topic_folder"))?;
        let tags: Vec<String> = args
            .get("tags")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let custom_title = args
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let custom_stem = args
            .get("file_stem")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        let ingest_to_wiki = args.get("ingest_to_wiki").and_then(Value::as_bool);
        let video_id = args
            .get("video_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if ingest_to_wiki == Some(false) && video_id.is_none() {
            return Err(host_tool_err(
                "INVALID_ARGUMENTS",
                "ingest_to_wiki=false requires a video_id source",
            ));
        }

        // Nhánh 1: Lưu transcript video YouTube (`video_id`).
        if let Some(video_id) = video_id {
            let yt_env = self.yt_env.as_ref().ok_or_else(|| {
                host_tool_err(
                    "YOUTUBE_ENV_UNAVAILABLE",
                    "YoutubeCollectorEnv chưa được gắn vào AddToSourcesTool",
                )
            })?;
            ctx.progress(&format!(
                "Đang lưu transcript video YouTube `{video_id}` vào `sources/{raw_topic}/`..."
            ));
            let notify_autoflow = yt_env
                .prepare_video_ingest(video_id, ingest_to_wiki)
                .await?;
            let written = yt_env
                .save_video_to_sources_with_autoflow(
                    video_id,
                    raw_topic,
                    custom_title,
                    custom_stem,
                    tags,
                    force,
                    notify_autoflow,
                )
                .await?;
            let written = match written {
                SaveSourceOutcome::Written(written) => written,
                SaveSourceOutcome::Existing { found, reason } => {
                    return Ok(existing_source_tool_outcome(&ctx, &found, reason));
                }
            };
            return Ok(host_tool_outcome(
                &ctx,
                written.agent_output,
                json!({
                    "source_rel_path": scoped_path(&written.path),
                    "vault_rel_path": written.path,
                    "topic_folder": written.topic_folder,
                    "docid": source_docid(&written.path),
                    "chars": written.body_char_count,
                    "lines": source_line_count(&self.engine, &written.path),
                    "origin": "youtube",
                    "video_id": video_id,
                    "autoflow_triggered": notify_autoflow,
                }),
            ));
        }

        // Nhánh 2: Lưu tài liệu PDF/Office (`pdf_doc_index` / `doc_index` / `pdf_path`)
        let pdf_idx = args
            .get("pdf_doc_index")
            .and_then(Value::as_u64)
            .filter(|&n| n > 0)
            .or_else(|| {
                args.get("doc_index")
                    .and_then(Value::as_u64)
                    .filter(|&n| n > 0)
            })
            .map(|n| n as usize);
        let pdf_path = args
            .get("pdf_path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        let has_markdown_body = args
            .get("markdown_body")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if (pdf_idx.is_some() || pdf_path.is_some()) && !has_markdown_body {
            let pdf_state = self.pdf_state.as_ref().ok_or_else(|| {
                host_tool_err(
                    "PDF_STATE_UNAVAILABLE",
                    "SharedPdfState chưa được gắn vào AddToSourcesTool",
                )
            })?;
            ctx.progress(&format!(
                "Đang lưu tài liệu PDF vào `sources/{raw_topic}/`..."
            ));
            let written = pdf_state
                .save_doc_to_sources(
                    pdf_idx,
                    pdf_path,
                    custom_stem,
                    raw_topic,
                    custom_title,
                    tags,
                    force,
                )
                .await?;
            let written = match written {
                SaveSourceOutcome::Written(written) => written,
                SaveSourceOutcome::Existing { found, reason } => {
                    return Ok(existing_source_tool_outcome(&ctx, &found, reason));
                }
            };
            return Ok(host_tool_outcome(
                &ctx,
                written.agent_output,
                json!({
                    "source_rel_path": scoped_path(&written.path),
                    "vault_rel_path": written.path,
                    "topic_folder": written.topic_folder,
                    "docid": source_docid(&written.path),
                    "chars": written.body_char_count,
                    "lines": source_line_count(&self.engine, &written.path),
                    "origin": "pdf",
                    "autoflow_triggered": true,
                }),
            ));
        }

        stage_markdown(
            &self.engine,
            &self.on_source_saved,
            &ctx,
            &args,
            MarkdownSource {
                topic: raw_topic,
                title: custom_title,
                stem: custom_stem,
                tags,
                force,
            },
        )
    }
}
