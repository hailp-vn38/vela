use crate::Wiki;
use crate::corpus::Corpus;
use crate::tools::paths::usize_arg;
use crate::tools::{ToolError, ToolResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn pretty(value: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

pub(in crate::tools) fn status(wiki: &Wiki) -> Result<ToolResult, ToolError> {
    let counts = wiki.maintain().status()?;
    let edges = wiki.graph().data(None)?.edges;
    let resolved = edges
        .iter()
        .filter(|e| e.resolved_rel_path.is_some())
        .count();
    let status = json!({
        "sources": counts.sources,
        "pages": counts.pages,
        "graph_links": edges.len(),
        "resolved_links": resolved,
        "unresolved_links": edges.len() - resolved,
    });
    Ok(ToolResult::new("wiki_status", pretty(&status), status))
}

pub(in crate::tools) fn lint(wiki: &Wiki) -> Result<ToolResult, ToolError> {
    let report = wiki.maintain().lint()?;
    let metadata = serde_json::to_value(&report).unwrap_or(Value::Null);
    Ok(ToolResult::new("wiki_lint", pretty(&report), metadata))
}

pub(in crate::tools) fn log_read(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let entries = wiki
        .maintain()
        .recent_logs(usize_arg(args, "limit").unwrap_or(10))?;
    Ok(ToolResult::new(
        "wiki_log",
        pretty(&entries),
        json!({"count": entries.len(), "entries": entries}),
    ))
}

pub(in crate::tools) fn schema_read(wiki: &Wiki) -> Result<ToolResult, ToolError> {
    let schema = wiki.maintain().schema()?;
    Ok(ToolResult::new(
        "wiki_schema",
        schema,
        json!({"file": "SCHEMA.md"}),
    ))
}

/// Frontmatter keys in use, with document counts and the most common values.
pub(in crate::tools) fn metadata(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let (wiki_docs, source_docs) = match args.get("collections").and_then(Value::as_array) {
        Some(items) if !items.is_empty() => (
            items.iter().any(|item| item == "wiki"),
            items.iter().any(|item| item == "sources" || item == "raw"),
        ),
        _ => (true, true),
    };
    let key_limit = usize_arg(args, "key_limit").unwrap_or(50);
    let value_limit = usize_arg(args, "value_limit").unwrap_or(10);
    let corpus = Corpus::load(&wiki.files(), wiki.root())?;
    let mut keys: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for doc in corpus
        .docs
        .iter()
        .filter(|doc| if doc.is_wiki { wiki_docs } else { source_docs })
    {
        let Some(map) = &doc.parsed.frontmatter.json_map else {
            continue;
        };
        for (key, value) in map {
            let (count, values) = keys.entry(key.clone()).or_default();
            *count += 1;
            let scalars = match value {
                Value::Array(items) => items.clone(),
                other => vec![other.clone()],
            };
            for scalar in scalars {
                let text = scalar
                    .as_str()
                    .map_or_else(|| scalar.to_string(), str::to_owned);
                *values.entry(text).or_default() += 1;
            }
        }
    }
    let mut keys: Vec<_> = keys.into_iter().collect();
    keys.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
    let keys: Vec<Value> = keys
        .into_iter()
        .take(key_limit)
        .map(|(key, (count, values))| {
            let mut values: Vec<_> = values.into_iter().collect();
            values.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let values: Vec<Value> = values
                .into_iter()
                .take(value_limit)
                .map(|(value, count)| json!({"value": value, "count": count}))
                .collect();
            json!({"key": key, "count": count, "values": values})
        })
        .collect();
    Ok(ToolResult::new(
        "wiki_metadata",
        pretty(&keys),
        json!({"keys": keys}),
    ))
}
