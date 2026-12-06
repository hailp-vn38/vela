//! Data types of the lint report.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintReport {
    /// Raw sources with no summary or link in `wiki/` yet.
    pub uningested_sources: Vec<UningestedSourceItem>,
    pub broken_links: Vec<BrokenLinkItem>,
    /// Wiki pages (index and log excepted) no other page links to.
    pub orphan_wiki_pages: Vec<String>,
    /// Plain-text mentions of an entity or concept page that are not `[[links]]`.
    pub unlinked_mentions: Vec<UnlinkedMentionItem>,
    /// Wiki pages older than the raw source they summarise.
    pub stale_wiki_pages: Vec<StaleWikiPageItem>,
    /// Lines carrying `CONTRADICTION:`, `[!WARNING]`, `TODO:`, `DATA GAP:` and the like.
    pub flagged_contradictions_or_gaps: Vec<FlaggedClaimItem>,
    pub missing_frontmatter_pages: Vec<String>,
    /// No broken links, orphans, stale pages or uningested sources.
    pub is_healthy: bool,
    /// Summary pages whose announced entity/concept pages are missing, or whose source changed.
    pub incomplete_ingests: Vec<IncompleteIngestItem>,
}

impl LintReport {
    /// `source_rel_path` (`sources/...`) still has ingest work left.
    pub fn is_source_pending(&self, source_rel_path: &str) -> bool {
        self.uningested_sources
            .iter()
            .any(|item| item.source_rel_path == source_rel_path)
            || self
                .incomplete_ingests
                .iter()
                .any(|item| item.source_rel_path == source_rel_path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncompleteIngestItem {
    pub source_rel_path: String,
    pub wiki_rel_path: String,
    /// Link targets (`concepts/...`, `entities/...`) the summary announces but do not exist.
    pub missing_targets: Vec<String>,
    /// The raw source is newer than its summary page.
    pub source_updated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaleWikiPageItem {
    pub wiki_rel_path: String,
    pub source_rel_path: String,
    pub source_mtime_ms: i64,
    pub wiki_mtime_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlaggedClaimItem {
    pub wiki_rel_path: String,
    pub line_number: usize,
    pub marker_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UningestedSourceItem {
    pub source_rel_path: String,
    pub expected_wiki_rel_path: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokenLinkItem {
    pub source_rel_path: String,
    pub raw_target: String,
    pub target_path_spec: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnlinkedMentionItem {
    pub page_rel_path: String,
    pub target_entity_or_concept: String,
    pub target_rel_path: String,
}
