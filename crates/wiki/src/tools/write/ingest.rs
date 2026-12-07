use crate::Wiki;
use crate::maintain::{FileSynthesisRequest, IngestSourceRequest};
use crate::tools::paths::str_arg;
use crate::tools::{ToolError, ToolResult};
use serde_json::{Value, json};

fn strings(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn text(args: &Value, key: &str) -> Result<String, ToolError> {
    str_arg(args, key).map(str::to_owned)
}

pub(in crate::tools) fn ingest_source(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let request = IngestSourceRequest {
        source_rel_path: text(args, "source_rel_path")?,
        target_wiki_path: args
            .get("target_wiki_path")
            .and_then(Value::as_str)
            .map(str::to_owned),
        raw_source_content: args
            .get("raw_source_content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        title: text(args, "title")?,
        one_line_summary: text(args, "one_line_summary")?,
        wiki_markdown_body: text(args, "wiki_markdown_body")?,
        tags: strings(args, "tags"),
        related_entities: strings(args, "related_entities"),
        related_concepts: strings(args, "related_concepts"),
    };
    let response = wiki.maintain().ingest_source_to_wiki(request)?;
    let wiki_rel_path = response.wiki_rel_path;
    let scoped = wiki_rel_path.trim_start_matches("wiki/").to_owned();
    let file_name = scoped.rsplit('/').next().unwrap_or(&scoped).to_owned();
    Ok(ToolResult::new(
        "wiki_ingest_source",
        format!("Ingested `{wiki_rel_path}`"),
        json!({
            "source_rel_path": response.source_rel_path,
            "wiki_scoped_path": scoped,
            "wiki_rel_path": wiki_rel_path,
            "file_name": file_name,
        }),
    ))
}

pub(in crate::tools) fn file_synthesis(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let request = FileSynthesisRequest {
        rel_path: text(args, "rel_path")?,
        query: text(args, "query")?,
        title: text(args, "title")?,
        one_line_summary: text(args, "one_line_summary")?,
        markdown_body: text(args, "markdown_body")?,
        tags: strings(args, "tags"),
    };
    let path = wiki.maintain().file_query_synthesis(request)?;
    Ok(ToolResult::new(
        "wiki_file_synthesis",
        format!("Filed synthesis `{path}`"),
        json!({"rel_path": path}),
    ))
}
