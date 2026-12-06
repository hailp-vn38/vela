//! What ingest work is left, as data: the server builds its own prompts from it.

use super::Maintain;
use super::lint_report::{IncompleteIngestItem, LintReport};
use super::topics::unsynthesized_topics;
use crate::WikiError;
use crate::corpus::{Corpus, Doc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiStatus {
    /// Raw files under `sources/`.
    pub sources: usize,
    /// Wiki pages, `index.md` and `log.md` excepted.
    pub pages: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSource {
    /// `sources/...`
    pub path: String,
    /// Set when a summary page exists but is unfinished or out of date.
    pub incomplete: Option<IncompleteIngestItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceEntry {
    pub path: String,
    pub modified_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestState {
    /// Sources still to ingest, in path order, quarantine not applied.
    pub pending: Vec<PendingSource>,
    /// Sources with nothing left to do.
    pub ingested_sources: Vec<SourceEntry>,
    /// `<domain>/<topic>` folders with source summaries but no synthesis page.
    pub unsynthesized_topics: Vec<String>,
    pub status: WikiStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceIngestState {
    NotIngested,
    /// A summary page exists, but pages it announces are missing or the source changed since.
    Incomplete,
    Ingested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMatch {
    pub path: String,
    pub ingest_state: SourceIngestState,
}

impl Maintain<'_> {
    pub fn ingest_state(&self) -> Result<IngestState, WikiError> {
        let corpus = Corpus::load(&self.files, self.root)?;
        let lint = self.lint()?;
        let mut pending: Vec<PendingSource> = lint
            .uningested_sources
            .iter()
            .map(|item| PendingSource {
                path: item.source_rel_path.clone(),
                incomplete: None,
            })
            .chain(lint.incomplete_ingests.iter().map(|item| PendingSource {
                path: item.source_rel_path.clone(),
                incomplete: Some(item.clone()),
            }))
            .collect();
        pending.sort_by(|a, b| a.path.cmp(&b.path));
        pending.dedup_by(|a, b| a.path == b.path);
        let pending_paths: HashSet<&str> = pending.iter().map(|p| p.path.as_str()).collect();

        let ingested_sources = corpus
            .docs
            .iter()
            .filter(|doc| !doc.is_wiki)
            .filter(|doc| !pending_paths.contains(doc.path.as_str()))
            .map(|doc| SourceEntry {
                path: doc.path.clone(),
                modified_ms: doc.mtime_ms,
            })
            .collect();
        Ok(IngestState {
            pending,
            ingested_sources,
            unsynthesized_topics: unsynthesized_topics(&corpus.docs),
            status: status_of(&corpus.docs),
        })
    }

    /// Raw sources that carry frontmatter `key`, as `(path, value)` in path order.
    pub fn sources_by_frontmatter(&self, key: &str) -> Result<Vec<(String, String)>, WikiError> {
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Ok(Vec::new());
        }
        let corpus = Corpus::load(&self.files, self.root)?;
        Ok(corpus
            .docs
            .iter()
            .filter(|doc| !doc.is_wiki)
            .filter_map(|doc| Some((doc.path.clone(), doc.frontmatter_str(key)?)))
            .collect())
    }

    /// The first source (in path order) whose frontmatter `key` equals `value`, with its ingest state.
    pub fn find_source_by_frontmatter(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<SourceMatch>, WikiError> {
        let Some((path, _)) = self
            .sources_by_frontmatter(key)?
            .into_iter()
            .find(|(_, found)| found == value)
        else {
            return Ok(None);
        };
        let lint = self.lint()?;
        Ok(Some(SourceMatch {
            ingest_state: state_of(&lint, &path),
            path,
        }))
    }
}

fn state_of(lint: &LintReport, path: &str) -> SourceIngestState {
    if lint
        .uningested_sources
        .iter()
        .any(|item| item.source_rel_path == path)
    {
        SourceIngestState::NotIngested
    } else if lint
        .incomplete_ingests
        .iter()
        .any(|item| item.source_rel_path == path)
    {
        SourceIngestState::Incomplete
    } else {
        SourceIngestState::Ingested
    }
}

pub(super) fn status_of(docs: &[Doc]) -> WikiStatus {
    WikiStatus {
        sources: docs.iter().filter(|doc| !doc.is_wiki).count(),
        pages: docs
            .iter()
            .filter(|doc| doc.is_wiki && !doc.is_system())
            .count(),
    }
}
