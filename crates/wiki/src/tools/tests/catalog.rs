use super::fixture;
use crate::tools::{Policy, is_read_only};
use std::collections::BTreeSet;

pub(super) const ALL: [&str; 15] = [
    "wiki_tree",
    "wiki_get",
    "wiki_multi_get",
    "wiki_query",
    "wiki_graph_neighbors",
    "wiki_metadata",
    "wiki_status",
    "wiki_log",
    "wiki_schema",
    "wiki_lint",
    "wiki_write_file",
    "wiki_patch_file",
    "wiki_delete_file",
    "wiki_ingest_source",
    "wiki_file_synthesis",
];

fn names(policy: &Policy) -> BTreeSet<String> {
    let (_dir, wiki) = fixture();
    wiki.tools()
        .with_policy(policy.clone())
        .definitions()
        .into_iter()
        .map(|spec| spec.name)
        .collect()
}

fn all() -> BTreeSet<String> {
    ALL.iter().map(|name| name.to_string()).collect()
}

#[test]
fn agent_policy_lists_every_tool_once() {
    assert_eq!(names(&Policy::agent_default()), all());
}

#[test]
fn mcp_policy_lists_the_same_tools_the_old_tool_host_did() {
    assert_eq!(names(&Policy::mcp_default()), all());
}

#[test]
fn disallowing_writes_hides_the_write_tools() {
    let policy = Policy {
        allow_write: false,
        ..Policy::agent_default()
    };
    let listed = names(&policy);
    assert!(listed.contains("wiki_status"));
    assert!(!listed.contains("wiki_write_file"));
    assert_eq!(listed.len(), 10);
}

#[test]
fn hidden_tools_are_not_listed() {
    let mut policy = Policy::agent_default();
    policy.hidden.insert("wiki_lint");
    assert!(!names(&policy).contains("wiki_lint"));
}

#[test]
fn definitions_have_object_schemas_without_unsupported_keywords() {
    let (_dir, wiki) = fixture();
    for spec in wiki.tools().definitions() {
        assert_eq!(spec.parameters["type"], "object", "{}", spec.name);
        assert!(!spec.description.is_empty());
        assert!(!spec.parameters.to_string().contains("\"default\""));
    }
}

#[test]
fn read_only_classification() {
    for name in [
        "wiki_tree",
        "wiki_query",
        "wiki_get",
        "wiki_lint",
        "wiki_log",
    ] {
        assert!(is_read_only(name), "{name}");
    }
    for name in ["wiki_write_file", "wiki_ingest_source", "wiki_unknown"] {
        assert!(!is_read_only(name), "{name}");
    }
}
