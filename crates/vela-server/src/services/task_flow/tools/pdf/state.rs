use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use orchestrator::ToolError;
use serde_json::json;
use wiki::{Wiki, WriteTopicSource, slugify};

use super::super::host_new::host_tool_err;
use super::super::sources::{
    OnSourceSaved,
    identity::{
        CONTENT_HASH_KEY, ContentTarget, ExistingReason, SaveSourceOutcome, content_sha256,
        resolve_content_target, sanitize_topic_folder,
    },
};
use super::convert::convert_document_with_anydoc;

const COLLECTOR_PREVIEW_CHARS: usize = 900;

/// Kết quả chuyển đổi một tài liệu PDF/Office sang GitHub-Flavored Markdown bằng `anydoc`.
#[derive(Clone, Debug)]
pub struct ConvertedPdfDoc {
    pub index: usize,
    pub source_path: PathBuf,
    pub file_name: String,
    pub file_stem: String,
    pub format_name: &'static str,
    pub inferred_title: String,
    pub outline_headings: Vec<String>,
    pub markdown: String,
    pub char_count: usize,
    pub line_count: usize,
    pub skipped_ocr_pages: Vec<u32>,
    pub total_pdf_pages: Option<u32>,
}

/// Trạng thái dùng chung giữa `AnydocInspectPdfTool` và `AnydocSaveToSourcesTool`.
pub struct SharedPdfState {
    pub engine: Wiki,
    pub on_source_saved: OnSourceSaved,
    pub work_dir: PathBuf,
    docs: Mutex<Vec<ConvertedPdfDoc>>,
}

impl SharedPdfState {
    pub fn new(engine: Wiki, on_source_saved: OnSourceSaved, work_dir: impl Into<PathBuf>) -> Self {
        Self {
            engine,
            on_source_saved,
            work_dir: work_dir.into(),
            docs: Mutex::new(Vec::new()),
        }
    }

    pub fn ensure_converted(
        &self,
        extra_path: Option<PathBuf>,
    ) -> std::result::Result<Vec<ConvertedPdfDoc>, ToolError> {
        let mut docs = self.docs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = extra_path
            && !docs.iter().any(|doc| doc.source_path == path)
        {
            let doc = convert_document_with_anydoc(docs.len() + 1, &path, Some(32_000))
                .map_err(|e| host_tool_err("ANYDOC_CONVERT_ERROR", e.to_string()))?;
            let _ = std::fs::create_dir_all(&self.work_dir);
            let snapshot_path = self.work_dir.join(format!("{}.anydoc.md", doc.file_stem));
            let _ = std::fs::write(&snapshot_path, &doc.markdown);
            docs.push(doc);
        }
        if docs.is_empty() {
            return Err(host_tool_err(
                "NO_PDF_INPUT",
                "Chưa có đường dẫn file PDF nào được cung cấp (truyền `pdf_path` hoặc đăng ký qua `set_input_paths`).",
            ));
        }
        Ok(docs.clone())
    }

    /// Lưu tài liệu đã chuyển đổi vào `sources/<topic_folder>/<stem>.md`.
    #[allow(clippy::too_many_arguments)]
    pub async fn save_doc_to_sources(
        self: &Arc<Self>,
        requested_idx: Option<usize>,
        extra_path: Option<PathBuf>,
        requested_stem: Option<&str>,
        raw_topic: &str,
        custom_title: Option<&str>,
        user_tags: Vec<String>,
        force: bool,
    ) -> std::result::Result<SaveSourceOutcome, ToolError> {
        let state = Arc::clone(self);
        let docs = tokio::task::spawn_blocking(move || state.ensure_converted(extra_path))
            .await
            .map_err(|e| host_tool_err("INTERNAL", e.to_string()))??;

        let clean_requested_stem = requested_stem.map(str::trim).filter(|s| !s.is_empty());

        let doc = docs
            .iter()
            .find(|d| {
                if let Some(idx) = requested_idx {
                    d.index == idx
                } else if let Some(st) = clean_requested_stem {
                    d.file_stem == slugify(st, 48) || d.file_name == st
                } else {
                    d.index == 1
                }
            })
            .cloned()
            .ok_or_else(|| {
                host_tool_err(
                    "INVALID_ARGUMENT",
                    format!(
                        "Không tìm thấy PDF khớp với doc_index={requested_idx:?} / file_stem={clean_requested_stem:?}"
                    ),
                )
            })?;

        let topic_folder = sanitize_topic_folder(raw_topic);
        let title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&doc.inferred_title)
            .to_string();

        let stem = clean_requested_stem
            .map(|s| slugify(s, 48))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| doc.file_stem.clone());

        let content_hash = content_sha256(&doc.markdown);
        let (topic_folder, stem) =
            match resolve_content_target(&self.engine, topic_folder, stem, &content_hash, force)? {
                ContentTarget::Existing(found) => {
                    return Ok(SaveSourceOutcome::Existing {
                        found,
                        reason: ExistingReason::SameIdentity,
                    });
                }
                ContentTarget::Write { topic_folder, stem } => (topic_folder, stem),
            };

        let mut tags = vec!["pdf".to_string(), "anydoc".to_string()];
        for clean in user_tags {
            let clean = clean.trim().to_string();
            if !clean.is_empty() && !tags.contains(&clean) {
                tags.push(clean);
            }
        }

        let mut extra_frontmatter = vec![
            ("source_format".to_string(), json!(doc.format_name)),
            ("converter".to_string(), json!("anydoc")),
            ("original_file".to_string(), json!(doc.file_name)),
            (CONTENT_HASH_KEY.to_string(), json!(content_hash)),
        ];
        let mut header_bullets = vec![
            ("File gốc".to_string(), format!("`{}`", doc.file_name)),
            (
                "Bộ chuyển đổi".to_string(),
                format!("`anydoc` (`{}` -> GFM Markdown)", doc.format_name),
            ),
        ];
        if let Some(total_pages) = doc.total_pdf_pages {
            extra_frontmatter.push(("total_pdf_pages".to_string(), json!(total_pages)));
            header_bullets.push((
                "Số trang PDF".to_string(),
                format!(
                    "{}/{} trang có text (bỏ qua trang thuần ảnh: {:?})",
                    total_pages.saturating_sub(doc.skipped_ocr_pages.len() as u32),
                    total_pages,
                    doc.skipped_ocr_pages
                ),
            ));
        }

        let written = self
            .engine
            .files()
            .write_topic_source(WriteTopicSource {
                topic_folder,
                file_stem: Some(stem),
                title,
                raw_body: doc.markdown.clone(),
                body_heading: Some("Extracted Document Markdown (via anydoc)".to_string()),
                tags,
                extra_frontmatter,
                header_bullets,
                preview_chars: Some(COLLECTOR_PREVIEW_CHARS),
            })
            .map_err(|e| host_tool_err("WIKI_SOURCE_WRITE_FAILED", e.to_string()))?;

        (self.on_source_saved)(&written.path);
        Ok(SaveSourceOutcome::Written(Box::new(written)))
    }
}
