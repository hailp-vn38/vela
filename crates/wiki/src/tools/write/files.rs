use crate::tools::paths::{scoped_path, str_arg, write_scope};
use crate::tools::{ToolError, ToolResult};
use crate::{Origin, Wiki};
use serde_json::{Value, json};

fn target(args: &Value) -> Result<String, ToolError> {
    scoped_path(write_scope(args)?, str_arg(args, "rel_path")?)
}

pub(in crate::tools) fn write_file(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let path = target(args)?;
    let content = str_arg(args, "content")?;
    let applied = wiki
        .files()
        .origin(Origin::Mcp)
        .write(&path, content, None)?;
    Ok(ToolResult::new(
        "wiki_write_file",
        format!("Updated `{path}`"),
        json!({"rel_path": path, "revision": applied.revision.map(|r| r.0)}),
    ))
}

pub(in crate::tools) fn patch_file(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let path = target(args)?;
    let files = wiki.files().origin(Origin::Mcp);
    let page = files.read(&path)?;
    let mut content = page.content;
    if let (Some(target), Some(replacement)) = (
        args.get("target_text").and_then(Value::as_str),
        args.get("replacement_text").and_then(Value::as_str),
    ) && !target.is_empty()
    {
        content = replace(&content, target, replacement)?;
    }
    if let Some(append) = args
        .get("append_text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        && !content.contains(append.trim())
    {
        if !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(append);
        if !content.ends_with('\n') {
            content.push('\n');
        }
    }
    let applied = files.write(&path, &content, Some(&page.revision))?;
    Ok(ToolResult::new(
        "wiki_patch_file",
        format!("Updated `{path}`"),
        json!({"rel_path": path, "revision": applied.revision.map(|r| r.0)}),
    ))
}

/// Replace `target`; a bare name also matches the same text wrapped as a `[[WikiLink]]`.
fn replace(content: &str, target: &str, replacement: &str) -> Result<String, ToolError> {
    if content.contains(target) {
        return Ok(content.replace(target, replacement));
    }
    let wrapped = format!(
        "[[{}]]",
        target.trim_start_matches("[[").trim_end_matches("]]")
    );
    if !content.contains(&wrapped) {
        return Err(ToolError::InvalidArguments("target_text not found".into()));
    }
    let replacement = replacement.trim();
    let link = if replacement.starts_with("[[") && replacement.ends_with("]]") {
        replacement.to_owned()
    } else {
        format!("[[{replacement}]]")
    };
    Ok(content.replace(&wrapped, &link))
}

pub(in crate::tools) fn delete_file(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let rel = str_arg(args, "rel_path").map(str::trim)?;
    if rel.is_empty() {
        return Err(ToolError::InvalidArguments("missing rel_path".into()));
    }
    let path = scoped_path(write_scope(args)?, rel)?;
    let files = wiki.files().origin(Origin::Mcp);
    let deleted = files.exists(&path)?;
    if deleted {
        files.delete(&path)?;
    }
    Ok(ToolResult::new(
        "wiki_delete_file",
        format!("deleted={deleted} path={rel}"),
        json!({"deleted": deleted, "rel_path": rel}),
    ))
}
