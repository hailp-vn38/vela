//! Markdown for ingested source summaries and filed syntheses (ported from
//! `llm-wiki-rs` `wiki/ingest.rs`; the Mermaid and media-link sanitising is not carried over).

use super::clock;
use super::ingest::{FileSynthesisRequest, IngestSourceRequest};

fn strip_leading_frontmatter(text: &str) -> &str {
    let trimmed = text.trim_start();
    let Some(after_open) = trimmed.strip_prefix("---\n") else {
        return trimmed;
    };
    match after_open.find("\n---\n") {
        Some(end) => after_open[end + 5..].trim_start(),
        None => trimmed,
    }
}

fn clean_tags(base: &str, extra: &[String]) -> Vec<String> {
    let mut tags = vec![base.to_string()];
    for tag in extra {
        let clean = tag.trim().trim_start_matches('#').to_string();
        if !clean.is_empty() && !tags.contains(&clean) {
            tags.push(clean);
        }
    }
    tags
}

fn yaml_list(items: &[String], indent: &str) -> String {
    items
        .iter()
        .map(|item| format!("{indent}- \"{item}\""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn missing_links(names: &[String], body: &str, folder: &str) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| {
            let clean = name.trim().trim_matches(|c| c == '[' || c == ']');
            let present = [
                format!("[[{clean}"),
                format!("[[{folder}/{clean}"),
                format!("[[wiki/{folder}/{clean}"),
            ]
            .iter()
            .any(|needle| body.contains(needle.as_str()));
            (!clean.is_empty() && !present).then(|| format!("[[{folder}/{clean}|{clean}]]"))
        })
        .collect()
}

pub(super) fn source_summary(
    req: &IngestSourceRequest,
    source_path: &str,
    previous_sources: &[String],
) -> String {
    let body = strip_leading_frontmatter(&req.wiki_markdown_body);
    let tags = clean_tags("wiki/source", &req.tags);
    let mut sources: Vec<String> = Vec::new();
    for path in previous_sources.iter().map(|p| p.trim().to_string()) {
        if !path.is_empty() && !sources.contains(&path) {
            sources.push(path);
        }
    }
    if !sources.iter().any(|p| p == source_path) {
        sources.push(source_path.to_string());
    }
    let links: Vec<String> = sources
        .iter()
        .map(|p| format!("[[{p}|{}]]", file_name(p)))
        .collect();
    let wikilink_yaml = links
        .iter()
        .map(|l| format!("  - \"{l}\""))
        .collect::<Vec<_>>()
        .join("\n");
    let plain_yaml = yaml_list(&sources, "      ");
    let title = req.title.replace('"', "\\\"");
    let summary = req.one_line_summary.replace('"', "\\\"");
    let count = sources.len();
    let now = clock::rfc3339_now();
    let primary = format!("[[{source_path}|{}]]", file_name(source_path));
    let tags_yaml = yaml_list(&tags, "  ");
    let qmd_tags_yaml = yaml_list(&tags, "      ");

    let mut out = format!(
        "---\ntitle: \"{title}\"\ncategory: \"source_summary\"\nsummary: \"{summary}\"\nsource_file: \"{primary}\"\nsource_count: {count}\nsources:\n{wikilink_yaml}\ntags:\n{tags_yaml}\nupdated_at: \"{now}\"\nqmd:\n  metadata:\n    category: \"source_summary\"\n    source_file: \"{source_path}\"\n    source_count: {count}\n    sources:\n{plain_yaml}\n    tags:\n{qmd_tags_yaml}\n---\n\n"
    );
    if !body.starts_with("# ") {
        out.push_str(&format!("# {}\n\n", req.title));
    }
    out.push_str(&format!(
        "> **Raw Sources:** {}  \n> **Summary:** {}\n\n",
        links.join(", "),
        req.one_line_summary.trim()
    ));
    out.push_str(body.trim());
    out.push('\n');

    let entities = missing_links(&req.related_entities, &req.wiki_markdown_body, "entities");
    let concepts = missing_links(&req.related_concepts, &req.wiki_markdown_body, "concepts");
    if !entities.is_empty() || !concepts.is_empty() {
        out.push_str("\n## Cross-References\n");
        if !entities.is_empty() {
            out.push_str(&format!("- **Entities:** {}\n", entities.join(", ")));
        }
        if !concepts.is_empty() {
            out.push_str(&format!("- **Concepts:** {}\n", concepts.join(", ")));
        }
    }
    out
}

pub(super) fn synthesis(req: &FileSynthesisRequest) -> String {
    let tags = clean_tags("wiki/synthesis", &req.tags);
    let title = req.title.replace('"', "\\\"");
    let summary = req.one_line_summary.replace('"', "\\\"");
    let query = req.query.replace('"', "\\\"");
    let now = clock::rfc3339_now();
    let tags_yaml = yaml_list(&tags, "  ");
    let qmd_tags_yaml = yaml_list(&tags, "      ");
    let mut out = format!(
        "---\ntitle: \"{title}\"\ncategory: \"synthesis\"\nsummary: \"{summary}\"\nquery: \"{query}\"\ntags:\n{tags_yaml}\nupdated_at: \"{now}\"\nqmd:\n  metadata:\n    category: \"synthesis\"\n    tags:\n{qmd_tags_yaml}\n---\n\n"
    );
    let body = strip_leading_frontmatter(&req.markdown_body);
    if !body.starts_with("# ") {
        out.push_str(&format!("# {}\n\n", req.title));
    }
    out.push_str(&format!(
        "> **Filed Query:** {}\n> **Summary:** {}\n\n",
        req.query.trim(),
        req.one_line_summary.trim()
    ));
    out.push_str(body.trim());
    out.push('\n');
    out
}
