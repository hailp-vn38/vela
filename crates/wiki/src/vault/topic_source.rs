//! Rendering of a categorised raw source (`sources/<domain>/<topic>/<stem>.md`).

use super::Revision;
use crate::markdown::{sanitize_topic_folder, slugify};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteTopicSource {
    /// Topic folder (e.g. `"algo-trading/mql5-dca"`), sanitised to `<domain>/<topic>`.
    pub topic_folder: String,
    /// File stem; derived from `title` via `slugify` when `None`.
    pub file_stem: Option<String>,
    pub title: String,
    pub raw_body: String,
    /// Heading above `raw_body` (default `"Raw Transcript"`).
    pub body_heading: Option<String>,
    /// `"wiki/source"` and `"topic/<topic_folder>"` are added automatically.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub extra_frontmatter: Vec<(String, serde_json::Value)>,
    #[serde(default)]
    pub header_bullets: Vec<(String, String)>,
    /// Characters of preview in `agent_output` (default 600).
    pub preview_chars: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WrittenTopicSource {
    /// Vault-relative path of the saved source.
    pub path: String,
    pub revision: Option<Revision>,
    pub topic_folder: String,
    pub domain: String,
    pub topic: String,
    /// `wiki/sources/<path inside sources/>`.
    pub expected_wiki_path: String,
    pub body_char_count: usize,
    pub body_line_count: usize,
    /// Compact text ready to hand back to a source-collecting agent.
    pub agent_output: String,
}

pub(super) struct Rendered {
    pub(super) path: String,
    pub(super) markdown: String,
    scoped_path: String,
    topic_folder: String,
    domain: String,
    topic: String,
    body_char_count: usize,
    body_line_count: usize,
}

fn yaml_scalar(value: &serde_json::Value, indent: &str, key: &str, out: &mut String) {
    match value {
        serde_json::Value::String(text) => {
            out.push_str(&format!(
                "{indent}{key}: \"{}\"\n",
                text.replace('"', "\\\"")
            ));
        }
        serde_json::Value::Number(number) => out.push_str(&format!("{indent}{key}: {number}\n")),
        serde_json::Value::Bool(flag) => out.push_str(&format!("{indent}{key}: {flag}\n")),
        _ => {}
    }
}

pub(super) fn render(req: &WriteTopicSource) -> Rendered {
    let topic_folder = sanitize_topic_folder(&req.topic_folder);
    let mut parts = topic_folder.split('/');
    let domain = parts.next().unwrap_or("general").to_string();
    let topic = parts.next().unwrap_or(&domain).to_string();

    let mut tags = vec!["wiki/source".to_string(), format!("topic/{topic_folder}")];
    for item in &req.tags {
        let clean = item.trim().trim_start_matches('#').to_string();
        if !clean.is_empty() && !tags.contains(&clean) {
            tags.push(clean);
        }
    }
    let list = |indent: &str| {
        tags.iter()
            .map(|tag| format!("{indent}- \"{tag}\""))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (yaml_tags, qmd_yaml_tags) = (list("  "), list("      "));

    let (mut extra_top, mut extra_qmd) = (String::new(), String::new());
    for (key, value) in &req.extra_frontmatter {
        yaml_scalar(value, "", key, &mut extra_top);
        yaml_scalar(value, "    ", key, &mut extra_qmd);
    }

    let char_count = req.raw_body.chars().count();
    let line_count = req.raw_body.lines().count().max(1);
    let escaped_title = req.title.replace('"', "\\\"");
    let heading = req.body_heading.as_deref().unwrap_or("Raw Transcript");

    let mut bullets = format!("- **Chủ đề (Topic Folder):** `{topic_folder}`\n");
    for (label, value) in &req.header_bullets {
        bullets.push_str(&format!("- **{label}:** {value}\n"));
    }
    bullets.push_str(&format!(
        "- **Độ dài Nội dung:** {char_count} ký tự ({line_count} dòng)\n"
    ));

    let markdown = format!(
        "---\ntitle: \"{escaped_title}\"\ncategory: \"raw_source\"\ndomain: \"{domain}\"\ntopic: \"{topic}\"\n{extra_top}tags:\n{yaml_tags}\nqmd:\n  metadata:\n    category: \"raw_source\"\n    domain: \"{domain}\"\n    topic: \"{topic}\"\n{extra_qmd}    tags:\n{qmd_yaml_tags}\n---\n\n# {}\n\n{bullets}\n## {heading}\n\n{}\n",
        req.title, req.raw_body
    );

    let stem = req
        .file_stem
        .as_deref()
        .filter(|stem| !stem.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| slugify(&req.title, 36));
    let scoped_path = format!("{topic_folder}/{}.md", stem.trim_end_matches(".md"));
    Rendered {
        path: format!("sources/{scoped_path}"),
        markdown,
        scoped_path,
        topic_folder,
        domain,
        topic,
        body_char_count: char_count,
        body_line_count: line_count,
    }
}

/// Head, middle and tail of `text`, capped at about `max` characters.
fn clip_transcript(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let part = max / 3;
    let mid = chars.len() / 2 - part / 2;
    let seg = |from: usize| chars[from..from + part].iter().collect::<String>();
    format!(
        "{}\n[...lược bớt để vừa context window; bản đầy đủ nằm trong sources/...]\n{}\n[...lược bớt...]\n{}",
        seg(0),
        seg(mid),
        seg(chars.len() - part)
    )
}

impl Rendered {
    pub(super) fn into_written(
        self,
        revision: Option<Revision>,
        req: &WriteTopicSource,
    ) -> WrittenTopicSource {
        let expected_wiki_path = format!("wiki/sources/{}", self.scoped_path);
        let preview_limit = req.preview_chars.filter(|&n| n > 0).unwrap_or(600);
        let preview = clip_transcript(&req.raw_body, preview_limit);
        let agent_output = format!(
            "RAW_SOURCE_SAVED: {}\nSOURCE_SCOPED_PATH: {}\nEXPECTED_WIKI_PATH: {}\nTOPIC_FOLDER: {}\nTITLE: {}\nCONTENT_LENGTH_CHARS: {}\nCONTENT_LINES: {}\n\n=== BEGIN SHORT PREVIEW ===\n{}\n=== END SHORT PREVIEW ===",
            self.path,
            self.scoped_path,
            expected_wiki_path,
            self.topic_folder,
            req.title,
            self.body_char_count,
            self.markdown.lines().count(),
            preview
        );
        WrittenTopicSource {
            path: self.path,
            revision,
            topic_folder: self.topic_folder,
            domain: self.domain,
            topic: self.topic,
            expected_wiki_path,
            body_char_count: self.body_char_count,
            body_line_count: self.body_line_count,
            agent_output,
        }
    }
}
