use crate::Wiki;
use crate::tools::paths::read_path;
use crate::tools::{ToolError, ToolResult};
use serde_json::{Value, json};

pub(in crate::tools) fn neighbors(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let graph = wiki.graph();
    let Some(file) = args.get("rel_path").and_then(Value::as_str) else {
        let data = graph.data(None)?;
        let content = serde_json::to_string_pretty(&data).unwrap_or_default();
        return Ok(ToolResult::new(
            "wiki_graph_neighbors",
            content,
            serde_json::to_value(&data).unwrap_or(Value::Null),
        ));
    };
    let path = read_path(file)?;
    let backlinks = graph.backlinks(&path)?;
    let outgoing = graph.outgoing(&path)?;
    let content = serde_json::to_string_pretty(&json!({
        "backlinks": backlinks,
        "outgoing_links": outgoing,
    }))
    .unwrap_or_default();
    Ok(ToolResult::new(
        "wiki_graph_neighbors",
        content,
        json!({
            "target": file,
            "backlinks_count": backlinks.len(),
            "outgoing_count": outgoing.len(),
            "backlinks": backlinks,
            "outgoing_links": outgoing,
        }),
    ))
}
