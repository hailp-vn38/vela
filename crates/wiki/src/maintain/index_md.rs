//! `wiki/index.md`: the content catalog of every wiki page, rebuilt after
//! changes under `wiki/`.

use crate::WikiError;
use crate::corpus::{Corpus, Doc};
use crate::markdown::strip_wikilink_targets;
use crate::vault::Files;
use std::collections::HashMap;

pub(crate) const INDEX_PATH: &str = "wiki/index.md";
const LOG_PATH: &str = "wiki/log.md";

const HEADER: &str = "---\ntitle: \"Wiki Master Index\"\ncategory: \"system\"\ntags:\n  - \"wiki/system\"\n  - \"wiki/index\"\n---\n\n# Wiki Knowledge Base Index\n\n> Content-oriented catalog of everything in the wiki.\n\n";

/// True when a change to one of `paths` makes `index.md` out of date.
pub(crate) fn affects_index(paths: &[String]) -> bool {
    paths
        .iter()
        .any(|path| path.starts_with("wiki/") && path != INDEX_PATH && path != LOG_PATH)
}

/// Rebuild `wiki/index.md`; leaves the file alone when the content is unchanged.
pub(crate) fn sync(files: &Files<'_>) -> Result<(), WikiError> {
    let corpus = Corpus::load(files)?;
    let snippet_paths: Vec<String> = corpus
        .docs
        .iter()
        .filter(|doc| doc.is_wiki && !doc.is_system())
        .filter(|doc| !has_summary(doc))
        .map(|doc| doc.path.clone())
        .collect();
    let snippets = files.index().prose_snippets(&snippet_paths)?;
    let content = render(&corpus.docs, &snippets);
    if let Ok(current) = files.read(INDEX_PATH)
        && current.content == content
    {
        return Ok(());
    }
    files.write_generated(INDEX_PATH, &content)
}

fn render(docs: &[Doc], snippets: &HashMap<String, String>) -> String {
    let mut groups: [Vec<&Doc>; 5] = Default::default();
    for doc in docs.iter().filter(|doc| doc.is_wiki && !doc.is_system()) {
        let slot = match doc.category().as_str() {
            "source_summary" => 0,
            "entity" => 1,
            "concept" => 2,
            "synthesis" => 3,
            _ => 4,
        };
        groups[slot].push(doc);
    }
    let sections = [
        (
            "## Source Summaries (`wiki/sources/`)",
            "_No source summaries ingested yet._",
        ),
        ("## Entities (`wiki/entities/`)", "_No entity pages yet._"),
        ("## Concepts (`wiki/concepts/`)", "_No concept pages yet._"),
        (
            "## Syntheses & Analyses (`wiki/syntheses/`)",
            "_No synthesis pages yet._",
        ),
        ("## Other Wiki Pages", ""),
    ];
    let mut md = HEADER.to_string();
    for (index, (heading, empty)) in sections.iter().enumerate() {
        if groups[index].is_empty() && empty.is_empty() {
            continue;
        }
        md.push_str(heading);
        md.push('\n');
        if groups[index].is_empty() {
            md.push_str(empty);
            md.push('\n');
        }
        for doc in &groups[index] {
            md.push_str(&entry_line(doc, snippets));
        }
        md.push('\n');
    }
    md
}

fn entry_line(doc: &Doc, snippets: &HashMap<String, String>) -> String {
    let target = doc.path.strip_suffix(".md").unwrap_or(&doc.path);
    let description = summary(doc, snippets.get(&doc.path).map(String::as_str))
        .unwrap_or_else(|| doc.title.clone());
    let updated = doc
        .frontmatter_str("updated_at")
        .filter(|value| value.len() >= 10)
        .map(|value| value[..10].to_string());
    match doc.source_rel_path() {
        Some(source) => {
            let count = source_count(doc);
            let date = updated.map_or(String::new(), |d| format!(", updated: {d}"));
            let name = doc.file_name();
            let source_name = source.rsplit('/').next().unwrap_or(&source);
            format!(
                "- [[{target}|{name}]] — {description} *(sources: {count}{date}, primary: [[{source}|{source_name}]])*\n"
            )
        }
        None => {
            let date = updated.map_or(String::new(), |d| format!(" *(updated: {d})*"));
            format!("- [[{target}|{}]] — {description}{date}\n", doc.title)
        }
    }
}

fn source_count(doc: &Doc) -> usize {
    let Some(map) = doc.json_map.as_ref() else {
        return 1;
    };
    if let Some(count) = map.get("source_count").and_then(|v| v.as_u64()) {
        return (count as usize).max(1);
    }
    map.get("sources")
        .and_then(|v| v.as_array())
        .map_or(1, |list| list.len().max(1))
}

fn has_summary(doc: &Doc) -> bool {
    doc.frontmatter_str("summary")
        .is_some_and(|summary| !summary.trim().is_empty())
}

/// Frontmatter `summary`, else a prose snippet queried from SQLite.
fn summary(doc: &Doc, snippet: Option<&str>) -> Option<String> {
    if let Some(text) = doc.frontmatter_str("summary") {
        let text = text.trim();
        if !text.is_empty() {
            return Some(strip_wikilink_targets(text));
        }
    }
    snippet.map(strip_wikilink_targets)
}
