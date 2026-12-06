mod files;
mod ingest;

use super::paths::str_arg;
use super::{ToolError, ToolResult};
use crate::{LogAction, NewLogEntry, Wiki};
use serde_json::{Value, json};

/// Run a tool call that changes the vault; `None` when the call only reads.
pub(super) fn run(wiki: &Wiki, name: &str, args: &Value) -> Option<Result<ToolResult, ToolError>> {
    Some(match name {
        "wiki_write_file" => files::write_file(wiki, args),
        "wiki_patch_file" => files::patch_file(wiki, args),
        "wiki_delete_file" => files::delete_file(wiki, args),
        "wiki_ingest_source" => ingest::ingest_source(wiki, args),
        "wiki_file_synthesis" => ingest::file_synthesis(wiki, args),
        _ if !super::policy::needs_write(name, args) => return None,
        "wiki_log" => log_append(wiki, args),
        "wiki_schema" => schema_write(wiki, args),
        _ => return None,
    })
}

fn log_append(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let title = str_arg(args, "title")?.to_owned();
    let action = match args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("update")
    {
        "init" => LogAction::Init,
        "ingest" => LogAction::Ingest,
        "query" => LogAction::Query,
        "lint" => LogAction::Lint,
        "update" => LogAction::Update,
        _ => LogAction::Custom,
    };
    let details = args
        .get("details")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    wiki.maintain().append_log(NewLogEntry {
        action,
        title: title.clone(),
        details,
    })?;
    Ok(ToolResult::new(
        "wiki_log",
        format!("appended `{title}`"),
        json!({"status": "appended", "title": title}),
    ))
}

fn schema_write(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let content = str_arg(args, "content")?;
    wiki.maintain().set_schema(content)?;
    Ok(ToolResult::new(
        "wiki_schema",
        "updated `SCHEMA.md`",
        json!({"status": "updated", "file": "SCHEMA.md"}),
    ))
}
