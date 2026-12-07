mod get;
mod graph;
mod info;
mod query;
mod tree;

use super::{ReadBudget, ToolError, ToolResult};
use crate::Wiki;
use serde_json::Value;

/// Run a read tool; `None` when `name` is not one.
pub(super) fn run(
    wiki: &Wiki,
    budget: &ReadBudget,
    name: &str,
    args: &Value,
) -> Option<Result<ToolResult, ToolError>> {
    Some(match name {
        "wiki_tree" => tree::tree(wiki, args),
        "wiki_query" => query::query(wiki, args),
        "wiki_get" => get::get(wiki, budget, args),
        "wiki_multi_get" => get::multi_get(wiki, budget, args),
        "wiki_metadata" => info::metadata(wiki, args),
        "wiki_status" => info::status(wiki),
        "wiki_graph_neighbors" => graph::neighbors(wiki, args),
        "wiki_lint" => info::lint(wiki),
        "wiki_log" => info::log_read(wiki, args),
        "wiki_schema" => info::schema_read(wiki),
        _ => return None,
    })
}
