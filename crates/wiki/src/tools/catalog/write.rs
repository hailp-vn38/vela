use super::spec;
use crate::tools::ToolSpec;
use serde_json::{Value, json};

fn scope_prop() -> Value {
    json!({"type": "string", "enum": ["wiki", "sources"], "description": "Target collection folder; defaults to 'wiki'."})
}

pub(super) fn specs() -> Vec<ToolSpec> {
    vec![
        spec(
            "wiki_write_file",
            "Create or overwrite a Markdown file inside `wiki` or `sources`; parent folders are created and the index is updated.",
            json!({
                "type": "object",
                "required": ["rel_path", "content"],
                "properties": {
                    "scope": scope_prop(),
                    "rel_path": {"type": "string", "description": "Path inside the collection (e.g. 'entities/rust.md')."},
                    "content": {"type": "string", "description": "Full Markdown content with YAML frontmatter and [[WikiLinks]]."}
                }
            }),
        ),
        spec(
            "wiki_patch_file",
            "Modify an existing Markdown file by replacing a target text block or appending a section.",
            json!({
                "type": "object",
                "required": ["rel_path"],
                "properties": {
                    "scope": scope_prop(),
                    "rel_path": {"type": "string"},
                    "target_text": {"type": "string", "description": "Exact text to replace."},
                    "replacement_text": {"type": "string", "description": "Replacement text."},
                    "append_text": {"type": "string", "description": "Text to append to the end of the file."}
                }
            }),
        ),
        spec(
            "wiki_delete_file",
            "Delete a duplicate or obsolete Markdown page inside `wiki` or `sources`.",
            json!({
                "type": "object",
                "required": ["rel_path"],
                "properties": {
                    "scope": scope_prop(),
                    "rel_path": {"type": "string", "description": "Path inside the collection to delete."}
                }
            }),
        ),
        spec(
            "wiki_ingest_source",
            "Ingest a raw source from `sources/` into `wiki/`: writes the summary page (keeping the source's file name), links both ways, updates `wiki/index.md` and logs to `wiki/log.md`.",
            json!({
                "type": "object",
                "required": ["source_rel_path", "title", "one_line_summary", "wiki_markdown_body"],
                "properties": {
                    "source_rel_path": {"type": "string", "description": "Path of the source inside `sources/`."},
                    "target_wiki_path": {"type": "string", "description": "Optional existing wiki path to update in place."},
                    "raw_source_content": {"type": "string", "description": "Optional: write this as the raw source first."},
                    "title": {"type": "string", "description": "Title of the wiki summary page."},
                    "one_line_summary": {"type": "string", "description": "One-line summary registered in `wiki/index.md`."},
                    "wiki_markdown_body": {"type": "string", "description": "Synthesized Markdown body with [[WikiLinks]]."},
                    "tags": {"type": "array", "items": {"type": "string"}},
                    "related_entities": {"type": "array", "items": {"type": "string"}},
                    "related_concepts": {"type": "array", "items": {"type": "string"}}
                }
            }),
        ),
        spec(
            "wiki_file_synthesis",
            "File a valuable answer, comparison or analysis back into `wiki/syntheses/` as a permanent page, updating `wiki/index.md` and logging a `query` entry.",
            json!({
                "type": "object",
                "required": ["rel_path", "query", "title", "one_line_summary", "markdown_body"],
                "properties": {
                    "rel_path": {"type": "string", "description": "Target file name inside `wiki/syntheses/`."},
                    "query": {"type": "string", "description": "The question that produced this synthesis."},
                    "title": {"type": "string"},
                    "one_line_summary": {"type": "string"},
                    "markdown_body": {"type": "string", "description": "Markdown content with [[WikiLinks]] citations."},
                    "tags": {"type": "array", "items": {"type": "string"}}
                }
            }),
        ),
    ]
}
