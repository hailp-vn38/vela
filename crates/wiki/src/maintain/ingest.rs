//! Writing ingest results into the vault. These are `pub(crate)`: the catalog
//! tools `wiki_ingest_source` and `wiki_file_synthesis` call them (ticket 06).
use super::blocks::{ParsedBlocks, parse_file_blocks};
use super::log::{LogAction, NewLogEntry};
use super::{Maintain, render};
use crate::WikiError;
use crate::corpus::clean_wikilink_path;
use crate::markdown::parse_frontmatter;

#[derive(Debug, Clone)]
pub(crate) struct IngestSourceRequest {
    /// `sources/...` path, or the path inside `sources/`.
    pub source_rel_path: String,
    /// Existing wiki page to update instead of `wiki/sources/<path>`.
    pub target_wiki_path: Option<String>,
    /// Content to save as the raw source first.
    pub raw_source_content: Option<String>,
    pub title: String,
    pub one_line_summary: String,
    pub wiki_markdown_body: String,
    pub tags: Vec<String>,
    pub related_entities: Vec<String>,
    pub related_concepts: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct IngestSourceResponse {
    pub source_rel_path: String,
    pub wiki_rel_path: String,
}

#[derive(Debug, Clone)]
pub(crate) struct FileSynthesisRequest {
    /// Path inside `wiki/`; placed under `syntheses/` when it is not already.
    pub rel_path: String,
    pub query: String,
    pub title: String,
    pub one_line_summary: String,
    pub markdown_body: String,
    pub tags: Vec<String>,
}

fn with_md(path: &str) -> String {
    let path = path.trim().trim_start_matches('/').replace('\\', "/");
    if path.ends_with(".md") {
        path
    } else {
        format!("{path}.md")
    }
}

impl Maintain<'_> {
    /// Write the summary page of a raw source; the page keeps the source's file name.
    pub(crate) fn ingest_source_to_wiki(
        &self,
        req: IngestSourceRequest,
    ) -> Result<IngestSourceResponse, WikiError> {
        let clean = with_md(&req.source_rel_path);
        let scoped = clean.strip_prefix("sources/").unwrap_or(&clean).to_string();
        let source_path = format!("sources/{scoped}");
        // A blank `raw_source_content` means "no new content": never let it
        // overwrite an existing source with nothing.
        match req
            .raw_source_content
            .as_deref()
            .filter(|raw| !raw.trim().is_empty())
        {
            Some(raw) => {
                self.files.write(&source_path, raw, None)?;
            }
            None if !self.files.exists(&source_path)? => {
                return Err(WikiError::NotFound(source_path));
            }
            None => {}
        }

        let target_scoped = match req
            .target_wiki_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
        {
            Some(custom) => {
                let clean = with_md(custom);
                clean.strip_prefix("wiki/").unwrap_or(&clean).to_string()
            }
            None => format!("sources/{scoped}"),
        };
        let wiki_path = format!("wiki/{target_scoped}");

        let previous: Vec<String> = match self.files.read(&wiki_path) {
            Ok(page) => parse_frontmatter(&page.content)
                .source_files
                .iter()
                .map(|raw| clean_wikilink_path(raw))
                .filter(|path| !path.is_empty())
                .collect(),
            Err(_) => Vec::new(),
        };
        let markdown = render::source_summary(&req, &source_path, &previous);
        self.files.write(&wiki_path, &markdown, None)?;

        let mut details = vec![
            format!("Source: `{source_path}`"),
            format!("Wiki page: `{wiki_path}`"),
        ];
        if !req.related_entities.is_empty() {
            details.push(format!(
                "Entities linked: {}",
                req.related_entities.join(", ")
            ));
        }
        if !req.related_concepts.is_empty() {
            details.push(format!(
                "Concepts linked: {}",
                req.related_concepts.join(", ")
            ));
        }
        self.append_log(NewLogEntry {
            action: LogAction::Ingest,
            title: scoped,
            details,
        })?;
        Ok(IngestSourceResponse {
            source_rel_path: source_path,
            wiki_rel_path: wiki_path,
        })
    }

    /// Write every `---FILE: wiki/...---` block of `raw_llm_output` (index and log excepted).
    /// Ported per ticket 04; no production caller yet.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn apply_ingest_file_blocks(
        &self,
        source_rel_path: &str,
        raw_llm_output: &str,
    ) -> Result<(ParsedBlocks, Vec<String>), WikiError> {
        let parsed = parse_file_blocks(raw_llm_output);
        let mut written = Vec::new();
        for block in &parsed.blocks {
            if block.path == "wiki/index.md" || block.path == "wiki/log.md" {
                continue;
            }
            self.files.write(&block.path, &block.content, None)?;
            written.push(block.path.clone());
        }
        if !written.is_empty() {
            self.append_log(NewLogEntry {
                action: LogAction::Ingest,
                title: source_rel_path.to_string(),
                details: written
                    .iter()
                    .map(|p| format!("Wrote wiki page: `{p}`"))
                    .collect(),
            })?;
        }
        Ok((parsed, written))
    }

    /// File a query answer back as `wiki/syntheses/...`; returns the page path.
    pub(crate) fn file_query_synthesis(
        &self,
        req: FileSynthesisRequest,
    ) -> Result<String, WikiError> {
        let clean = with_md(&req.rel_path);
        let stripped = clean.strip_prefix("wiki/").unwrap_or(&clean);
        let scoped = if stripped.starts_with("syntheses/") {
            stripped.to_string()
        } else {
            format!("syntheses/{stripped}")
        };
        let path = format!("wiki/{scoped}");
        self.files.write(&path, &render::synthesis(&req), None)?;
        self.append_log(NewLogEntry {
            action: LogAction::Query,
            title: req.query.clone(),
            details: vec![
                format!("Filed synthesis page: `{path}`"),
                format!("Title: {}", req.title),
            ],
        })?;
        Ok(path)
    }
}
