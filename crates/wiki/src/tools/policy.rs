use std::collections::BTreeSet;

/// Which tools a caller sees and how large a result may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// Write tools are listed and callable only when this is set.
    pub allow_write: bool,
    pub max_result_chars: usize,
    /// Tools withheld from listing and calls.
    pub hidden: BTreeSet<&'static str>,
}

impl Policy {
    /// Every tool, no size cap beyond the call's read budget.
    pub fn agent_default() -> Self {
        Self {
            allow_write: true,
            max_result_chars: usize::MAX,
            hidden: BTreeSet::new(),
        }
    }

    /// What the old MCP host offered: every tool, results capped at 12k chars.
    pub fn mcp_default() -> Self {
        Self {
            max_result_chars: 12_000,
            ..Self::agent_default()
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self::agent_default()
    }
}

/// Tools that never change the vault. `wiki_log` (append) and `wiki_schema`
/// (write) still need write access in those modes.
pub fn is_read_only(name: &str) -> bool {
    matches!(
        name,
        "wiki_tree"
            | "wiki_query"
            | "wiki_get"
            | "wiki_multi_get"
            | "wiki_metadata"
            | "wiki_status"
            | "wiki_graph_neighbors"
            | "wiki_lint"
            | "wiki_log"
            | "wiki_schema"
    )
}

/// Whether this particular call changes the vault.
pub(super) fn needs_write(name: &str, args: &serde_json::Value) -> bool {
    let mode = args.get("mode").and_then(serde_json::Value::as_str);
    match name {
        "wiki_log" => mode.is_some_and(|m| m.eq_ignore_ascii_case("append")),
        "wiki_schema" => mode.is_some_and(|m| m.eq_ignore_ascii_case("write")),
        other => !is_read_only(other),
    }
}
