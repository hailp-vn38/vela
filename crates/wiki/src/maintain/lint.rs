//! Vault health check (`maintain().lint()`): ported from `llm-wiki-rs` `wiki/linter.rs`.

use super::Maintain;
use crate::WikiError;
use crate::corpus::{Corpus, Doc};
use crate::graph::{GraphEdge, build_edges};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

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

/// Source files may be rewritten a hair after their summary in quick sequences.
const MTIME_TOLERANCE_MS: i64 = 100;

impl Maintain<'_> {
    pub fn lint(&self) -> Result<LintReport, WikiError> {
        let corpus = Corpus::load(&self.files, self.root)?;
        Ok(run(&corpus.docs, self.root))
    }
}

fn run(docs: &[Doc], root: &Path) -> LintReport {
    let edges = build_edges(docs);
    let wiki_docs: Vec<&Doc> = docs.iter().filter(|doc| doc.is_wiki).collect();
    let system_docs: HashSet<&str> = docs
        .iter()
        .filter(|doc| doc.is_system())
        .map(|doc| doc.path.as_str())
        .collect();
    let wiki_paths: HashSet<&str> = wiki_docs.iter().map(|doc| doc.path.as_str()).collect();

    let mut covered: HashSet<String> = wiki_docs
        .iter()
        .filter_map(|doc| doc.source_rel_path())
        .collect();
    for edge in &edges {
        let from_wiki = wiki_paths.contains(edge.source_rel_path.as_str());
        if from_wiki
            && !system_docs.contains(edge.source_rel_path.as_str())
            && let Some(target) = &edge.resolved_rel_path
        {
            covered.insert(target.clone());
        }
    }

    let source_mtime = |path: &str| docs.iter().find(|d| d.path == path).map(|d| d.mtime_ms);
    let mut uningested_sources = Vec::new();
    for doc in docs.iter().filter(|doc| !doc.is_wiki) {
        let expected = format!("wiki/sources/{}", doc.scoped);
        if !covered.contains(&doc.path) && !wiki_paths.contains(expected.as_str()) {
            uningested_sources.push(UningestedSourceItem {
                source_rel_path: doc.path.clone(),
                expected_wiki_rel_path: expected,
                file_name: doc.file_name().to_string(),
            });
        }
    }

    let broken_links: Vec<BrokenLinkItem> = edges
        .iter()
        .filter(|edge| edge.resolved_rel_path.is_none())
        .filter(|edge| !asset_exists(root, &edge.target_path_spec))
        .map(|edge| BrokenLinkItem {
            source_rel_path: edge.source_rel_path.clone(),
            raw_target: edge.raw_target.clone(),
            target_path_spec: edge.target_path_spec.clone(),
            line_number: edge.line_number,
        })
        .collect();

    let linked_targets: HashSet<&str> = edges
        .iter()
        .filter(|edge| !system_docs.contains(edge.source_rel_path.as_str()))
        .filter_map(|edge| {
            let target = edge.resolved_rel_path.as_deref()?;
            (target != edge.source_rel_path).then_some(target)
        })
        .collect();
    let with_outbound: HashSet<&str> = edges
        .iter()
        .filter(|edge| {
            edge.resolved_rel_path
                .as_deref()
                .is_some_and(|t| t != edge.source_rel_path)
        })
        .map(|edge| edge.source_rel_path.as_str())
        .collect();

    let mut orphan_wiki_pages = Vec::new();
    let mut missing_frontmatter_pages = Vec::new();
    for doc in wiki_docs.iter().filter(|doc| !doc.is_system()) {
        let inbound = linked_targets.contains(doc.path.as_str());
        let outbound = with_outbound.contains(doc.path.as_str());
        let orphan = if doc.category() == "source_summary" {
            !inbound && !outbound
        } else {
            !inbound
        };
        if orphan {
            orphan_wiki_pages.push(doc.path.clone());
        }
        if doc.parsed.frontmatter.json_map.is_none() {
            missing_frontmatter_pages.push(doc.path.clone());
        }
    }

    let unlinked_mentions = unlinked_mentions(&wiki_docs, &edges);

    let mut stale_wiki_pages = Vec::new();
    let mut flagged = Vec::new();
    for doc in wiki_docs.iter().filter(|doc| !doc.is_system()) {
        if let Some(source) = doc.source_rel_path()
            && let Some(mtime) = source_mtime(&source)
            && mtime > doc.mtime_ms + MTIME_TOLERANCE_MS
        {
            stale_wiki_pages.push(StaleWikiPageItem {
                wiki_rel_path: doc.path.clone(),
                source_rel_path: source,
                source_mtime_ms: mtime,
                wiki_mtime_ms: doc.mtime_ms,
            });
        }
        for (index, line) in doc.parsed.frontmatter.body.lines().enumerate() {
            let upper = line.to_ascii_uppercase();
            if [
                "CONTRADICTION:",
                "[!WARNING]",
                "[!CAUTION]",
                "DATA GAP:",
                "TODO:",
            ]
            .iter()
            .any(|marker| upper.contains(marker))
            {
                flagged.push(FlaggedClaimItem {
                    wiki_rel_path: doc.path.clone(),
                    line_number: index + 1,
                    marker_text: line.trim().to_string(),
                });
            }
        }
    }

    let mut incomplete_ingests = Vec::new();
    for doc in &wiki_docs {
        if !doc.scoped.starts_with("sources/") {
            continue;
        }
        let Some(source) = doc.source_rel_path() else {
            continue;
        };
        let mut missing_targets: Vec<String> = broken_links
            .iter()
            .filter(|item| item.source_rel_path == doc.path)
            .map(|item| {
                item.target_path_spec
                    .trim_start_matches("wiki/")
                    .to_string()
            })
            .filter(|target| target.starts_with("entities/") || target.starts_with("concepts/"))
            .collect();
        missing_targets.sort();
        missing_targets.dedup();
        let source_updated = stale_wiki_pages.iter().any(|s| s.wiki_rel_path == doc.path);
        if !missing_targets.is_empty() || source_updated {
            incomplete_ingests.push(IncompleteIngestItem {
                source_rel_path: source,
                wiki_rel_path: doc.path.clone(),
                missing_targets,
                source_updated,
            });
        }
    }

    let is_healthy = uningested_sources.is_empty()
        && broken_links.is_empty()
        && orphan_wiki_pages.is_empty()
        && stale_wiki_pages.is_empty();
    LintReport {
        uningested_sources,
        broken_links,
        orphan_wiki_pages,
        unlinked_mentions,
        stale_wiki_pages,
        flagged_contradictions_or_gaps: flagged,
        missing_frontmatter_pages,
        is_healthy,
        incomplete_ingests,
    }
}

fn unlinked_mentions(wiki_docs: &[&Doc], edges: &[GraphEdge]) -> Vec<UnlinkedMentionItem> {
    let linked: HashSet<(&str, &str)> = edges
        .iter()
        .filter_map(|edge| {
            Some((
                edge.source_rel_path.as_str(),
                edge.resolved_rel_path.as_deref()?,
            ))
        })
        .collect();
    let targets: Vec<&&Doc> = wiki_docs
        .iter()
        .filter(|doc| matches!(doc.category().as_str(), "entity" | "concept"))
        .collect();
    let mut found = Vec::new();
    for doc in wiki_docs.iter().filter(|doc| !doc.is_system()) {
        let body = doc.parsed.frontmatter.body.to_ascii_lowercase();
        for target in &targets {
            if target.path == doc.path
                || linked.contains(&(doc.path.as_str(), target.path.as_str()))
            {
                continue;
            }
            let stem = target.stem().to_ascii_lowercase();
            let title = target.parsed.title.to_ascii_lowercase();
            if (stem.len() >= 3 && contains_whole_word(&body, &stem))
                || (title.len() >= 3 && contains_whole_word(&body, &title))
            {
                found.push(UnlinkedMentionItem {
                    page_rel_path: doc.path.clone(),
                    target_entity_or_concept: target.stem().to_string(),
                    target_rel_path: target.path.clone(),
                });
            }
        }
    }
    found
}

fn asset_exists(root: &Path, spec: &str) -> bool {
    let clean = spec.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains("..") {
        return false;
    }
    [
        root.join(clean),
        root.join("sources").join(clean),
        root.join("sources/assets").join(clean),
        root.join("wiki").join(clean),
    ]
    .iter()
    .any(|path| path.is_file())
}

fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    haystack.match_indices(needle).any(|(index, _)| {
        let before = haystack[..index]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word(c));
        let after = haystack[index + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !is_word(c));
        before && after
    })
}
