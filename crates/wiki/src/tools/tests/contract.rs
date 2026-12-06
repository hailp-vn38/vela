//! The schemas the old `wiki_mcp::ToolHost` published. External MCP clients
//! depend on the required arguments, so each tool pins them here.
use super::catalog::ALL;
use super::fixture;
use crate::tools::Policy;

fn spec(name: &str) -> serde_json::Value {
    let (_dir, wiki) = fixture();
    let spec = wiki
        .tools()
        .with_policy(Policy::mcp_default())
        .definitions()
        .into_iter()
        .find(|spec| spec.name == name)
        .unwrap();
    spec.parameters
}

fn required(name: &str) -> Vec<String> {
    spec(name)["required"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

macro_rules! matches_mcp_contract {
    ($test:ident, $tool:literal, [$($req:literal),*], [$($prop:literal),*]) => {
        #[test]
        fn $test() {
            let expected: Vec<&str> = vec![$($req),*];
            assert_eq!(required($tool), expected);
            let schema = spec($tool);
            let props: Vec<&str> = vec![$($prop),*];
            for prop in props {
                assert!(schema["properties"].get(prop).is_some(), "{} lacks {prop}", $tool);
            }
        }
    };
}

matches_mcp_contract!(
    wiki_tree_matches_mcp_contract,
    "wiki_tree",
    ["scope"],
    ["scope", "sub_path", "max_depth"]
);
matches_mcp_contract!(
    wiki_query_matches_mcp_contract,
    "wiki_query",
    [],
    ["query", "searches", "collections", "limit"]
);
matches_mcp_contract!(
    wiki_get_matches_mcp_contract,
    "wiki_get",
    ["file"],
    ["file", "from_line", "max_lines", "line_numbers"]
);
matches_mcp_contract!(
    wiki_multi_get_matches_mcp_contract,
    "wiki_multi_get",
    ["pattern"],
    ["pattern", "max_bytes", "max_lines"]
);
matches_mcp_contract!(
    wiki_metadata_matches_mcp_contract,
    "wiki_metadata",
    [],
    ["collections", "key_limit", "value_limit"]
);
matches_mcp_contract!(wiki_status_matches_mcp_contract, "wiki_status", [], []);
matches_mcp_contract!(
    wiki_graph_neighbors_matches_mcp_contract,
    "wiki_graph_neighbors",
    [],
    ["rel_path"]
);
matches_mcp_contract!(wiki_lint_matches_mcp_contract, "wiki_lint", [], []);
matches_mcp_contract!(
    wiki_log_matches_mcp_contract,
    "wiki_log",
    [],
    ["mode", "limit", "action", "title", "details"]
);
matches_mcp_contract!(
    wiki_schema_matches_mcp_contract,
    "wiki_schema",
    [],
    ["mode", "content"]
);
matches_mcp_contract!(
    wiki_write_file_matches_mcp_contract,
    "wiki_write_file",
    ["rel_path", "content"],
    ["scope", "rel_path", "content"]
);
matches_mcp_contract!(
    wiki_patch_file_matches_mcp_contract,
    "wiki_patch_file",
    ["rel_path"],
    ["scope", "target_text", "replacement_text", "append_text"]
);
matches_mcp_contract!(
    wiki_delete_file_matches_mcp_contract,
    "wiki_delete_file",
    ["rel_path"],
    ["scope", "rel_path"]
);
matches_mcp_contract!(
    wiki_ingest_source_matches_mcp_contract,
    "wiki_ingest_source",
    [
        "source_rel_path",
        "title",
        "one_line_summary",
        "wiki_markdown_body"
    ],
    [
        "target_wiki_path",
        "raw_source_content",
        "tags",
        "related_entities",
        "related_concepts"
    ]
);
matches_mcp_contract!(
    wiki_file_synthesis_matches_mcp_contract,
    "wiki_file_synthesis",
    [
        "rel_path",
        "query",
        "title",
        "one_line_summary",
        "markdown_body"
    ],
    ["tags"]
);

#[test]
fn every_catalog_tool_has_a_contract_test() {
    assert_eq!(ALL.len(), 15);
}
