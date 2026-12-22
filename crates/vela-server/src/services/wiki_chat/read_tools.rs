//! The read-only Wiki tools the model may call, and what their results prove.
use super::answer_graph::{Evidence, EvidenceTier};
use crate::{providers::llm::ToolCall, tools::knowledge_mcp::bound_result_chars};
use ::wiki::{Access, CallCtx, ReadBudget, ToolError, ToolResult, Wiki};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(crate) const ASK_TOOLS: &[&str] = &["wiki_query", "wiki_get", "wiki_multi_get"];
const MAX_QUERY_SNIPPET_CHARS: usize = 800;
pub(super) const MAX_PINNED_FILES: usize = 4;

pub(super) async fn execute_read_tool(
    engine: Wiki,
    tool_name: &str,
    mut arguments: Value,
    max_chars: usize,
    cancellation: CancellationToken,
    deadline: tokio::time::Instant,
) -> Result<ToolResult, ReadToolError> {
    crate::tools::knowledge_mcp::normalize_wiki_tool_arguments(tool_name, &mut arguments);
    let tool_name = tool_name.to_owned();
    let ctx = CallCtx {
        access: Access::ReadOnly,
        cancel: cancellation.clone(),
        budget: ReadBudget {
            default_lines: 160,
            // `wiki` drops the evidence lists from a result it has to cut; `tool_result_for_llm`
            // cuts to `max_chars` itself, so leave room for the lists to survive.
            max_window_chars: max_chars.saturating_mul(8),
            compact_index_max_chars: max_chars,
        },
    };
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => Err(ReadToolError::Cancelled),
        _ = tokio::time::sleep_until(deadline) => Err(ReadToolError::Timeout),
        result = async move { engine.tools().call(&ctx, &tool_name, arguments).await } => {
            result.map_err(ReadToolError::from)
        }
    }
}

pub(super) enum ReadToolError {
    Cancelled,
    Timeout,
    Failed {
        code: &'static str,
        message: Option<String>,
    },
}

impl From<ToolError> for ReadToolError {
    /// Only errors about the model's own arguments carry a message: it can act on
    /// those, while storage errors may name absolute vault paths.
    fn from(error: ToolError) -> Self {
        let (code, message) = match &error {
            ToolError::InvalidArguments(message) => ("invalid_arguments", Some(message.clone())),
            ToolError::Cancelled => return Self::Cancelled,
            ToolError::Timeout => return Self::Timeout,
            ToolError::ExecutionFailed(message) if message.starts_with("Document not found") => {
                ("not_found", Some(message.clone()))
            }
            _ => ("knowledge_unavailable", None),
        };
        Self::Failed { code, message }
    }
}

/// The filter schema names operators but not the AST shape, so models guess it
/// and get rejected. Plain search is enough for a Wiki chat question.
pub(super) fn without_filter_parameter(mut parameters: Value) -> Value {
    if let Some(properties) = parameters
        .get_mut("properties")
        .and_then(Value::as_object_mut)
    {
        properties.remove("filter");
    }
    parameters
}

pub(super) fn record_evidence(evidence: &mut Evidence, tool_name: &str, metadata: &Value) -> bool {
    let tier = match tool_name {
        "wiki_query" => EvidenceTier::Retrieved,
        "wiki_get" | "wiki_multi_get" => EvidenceTier::Read,
        _ => return false,
    };
    let mut changed = false;
    for (path, score) in evidence_records(tool_name, metadata) {
        changed |= evidence.record(path, tier, score);
    }
    changed
}

pub(super) fn tool_result_for_llm(tool_name: &str, outcome: ToolResult, max_chars: usize) -> Value {
    let result = if tool_name == "wiki_query" {
        json!({"content": compact_query_results(&outcome.metadata, max_chars)})
    } else {
        json!({"content": outcome.content, "metadata": outcome.metadata})
    };
    let mut bounded = bound_result_chars(result, max_chars);
    bounded["untrusted_data"] = Value::Bool(true);
    bounded
}

/// Ranks every hit in plain text. The full result repeats link lists for each hit,
/// so bounding it would cut off the lower ranks before the model could see them.
fn compact_query_results(metadata: &Value, max_chars: usize) -> String {
    let results = metadata
        .get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if results.is_empty() {
        return "No results.".to_owned();
    }
    let max_snippet_chars = (max_chars / 2 / results.len()).clamp(120, MAX_QUERY_SNIPPET_CHARS);
    let text_field = |result: &Value, name: &str| {
        result
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    results
        .iter()
        .enumerate()
        .map(|(index, result)| {
            let snippet = text_field(result, "snippet")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(max_snippet_chars)
                .collect::<String>();
            format!(
                "{}. {} | {} | score {:.2}\n{snippet}",
                index + 1,
                match text_field(result, "path") {
                    path if path.is_empty() => text_field(result, "rel_path"),
                    path => path,
                },
                text_field(result, "title"),
                result
                    .get("score")
                    .and_then(Value::as_f64)
                    .unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub(super) fn evidence_paths(tool_name: &str, metadata: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    for (path, _) in evidence_records(tool_name, metadata) {
        push_evidence_path(&mut paths, Some(path));
    }
    paths
}

fn evidence_records<'a>(tool_name: &str, metadata: &'a Value) -> Vec<(&'a str, Option<f32>)> {
    let mut records = Vec::new();
    match tool_name {
        "wiki_query" => {
            if let Some(results) = metadata.get("results").and_then(Value::as_array) {
                for result in results {
                    if let Some(path) = result
                        .get("path")
                        .or_else(|| result.get("rel_path"))
                        .and_then(Value::as_str)
                    {
                        let score = result
                            .get("score")
                            .and_then(Value::as_f64)
                            .map(|value| value as f32);
                        records.push((path, score));
                    }
                }
            }
        }
        "wiki_get" => {
            if let Some(path) = metadata.get("rel_path").and_then(Value::as_str) {
                records.push((path, None));
            }
        }
        "wiki_multi_get" => {
            if let Some(docs) = metadata
                .get("files")
                .or_else(|| metadata.get("docs"))
                .and_then(Value::as_array)
            {
                for doc in docs {
                    if let Some(path) = doc
                        .pointer("/info/rel_path")
                        .or_else(|| doc.get("rel_path"))
                        .and_then(Value::as_str)
                    {
                        records.push((path, None));
                    }
                }
            }
        }
        _ => {}
    }
    records
}

fn push_evidence_path(paths: &mut Vec<String>, path: Option<&str>) {
    let Some(path) = path else { return };
    if paths.len() >= 20
        || !is_vault_page_path(path)
        || paths.iter().any(|existing| existing == path)
    {
        return;
    }
    paths.push(path.to_owned());
}

fn is_vault_page_path(path: &str) -> bool {
    path.len() <= 512
        && (path.starts_with("wiki/") || path.starts_with("sources/"))
        && !std::path::Path::new(path).is_absolute()
        && !path.contains('\\')
        && !path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
}

/// Pinned files go through the same read as a model's `wiki_get`, so they are
/// bounded, marked untrusted and count as evidence the answer may cite.
pub(super) fn pinned_read_calls(paths: Vec<String>) -> Option<Vec<ToolCall>> {
    if paths.len() > MAX_PINNED_FILES || !paths.iter().all(|path| is_vault_page_path(path)) {
        return None;
    }
    let mut unique: Vec<String> = Vec::new();
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    Some(
        unique
            .into_iter()
            .enumerate()
            .map(|(index, path)| ToolCall {
                id: format!("pinned-{index}"),
                name: "wiki_get".to_owned(),
                arguments: json!({ "file": path }),
                signature: None,
            })
            .collect(),
    )
}
