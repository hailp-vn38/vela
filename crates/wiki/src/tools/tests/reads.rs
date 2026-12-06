use super::{call, fixture};
use crate::tools::Access::ReadOnly;
use serde_json::json;

fn seed(wiki: &crate::Wiki) {
    let files = wiki.files();
    files
        .write(
            "wiki/entities/rust.md",
            "---\ntitle: Rust\ntags: [lang]\n---\n# Rust\n\nSee [[ownership]].\n",
            None,
        )
        .unwrap();
    files
        .write(
            "wiki/concepts/ownership.md",
            "---\ntitle: Ownership\ntags: [lang]\n---\n# Ownership\n\nBorrowing rules.\n",
            None,
        )
        .unwrap();
    files.write("sources/raw.md", "raw text", None).unwrap();
}

#[tokio::test]
async fn tree_renders_ascii_and_honours_sub_path_and_depth() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let all = call(&tools, ReadOnly, "wiki_tree", json!({"scope": "wiki"}))
        .await
        .unwrap();
    assert!(all.content.contains("rust.md"));
    assert!(all.metadata["total_files"].as_u64().unwrap() >= 2);
    let sub = call(
        &tools,
        ReadOnly,
        "wiki_tree",
        json!({"scope":"wiki","sub_path":"concepts"}),
    )
    .await
    .unwrap();
    assert!(sub.content.contains("ownership.md") && !sub.content.contains("rust.md"));
    let missing = call(
        &tools,
        ReadOnly,
        "wiki_tree",
        json!({"scope":"wiki","sub_path":"nope"}),
    )
    .await;
    assert!(missing.is_err());
    let shallow = call(
        &tools,
        ReadOnly,
        "wiki_tree",
        json!({"scope":"all","max_depth":0}),
    )
    .await
    .unwrap();
    assert!(!shallow.content.contains("rust.md"));
}

#[tokio::test]
async fn get_returns_numbered_windows() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let get = call(
        &tools,
        ReadOnly,
        "wiki_get",
        json!({"file":"entities/rust","from_line":6,"max_lines":1,"line_numbers":true}),
    )
    .await
    .unwrap();
    assert!(get.content.starts_with("FILE: wiki/entities/rust.md"));
    assert!(
        get.content.contains("6\t") || get.content.contains("6:"),
        "{}",
        get.content
    );
    assert_eq!(get.metadata["rel_path"], "wiki/entities/rust.md");
    let missing = call(&tools, ReadOnly, "wiki_get", json!({"file":"wiki/none.md"})).await;
    assert!(missing.is_err());
}

#[tokio::test]
async fn multi_get_accepts_lists_and_globs() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let list = call(
        &tools,
        ReadOnly,
        "wiki_multi_get",
        json!({"pattern":"wiki/entities/rust.md, sources/raw.md"}),
    )
    .await
    .unwrap();
    assert_eq!(list.metadata["count"], 2);
    let glob = call(
        &tools,
        ReadOnly,
        "wiki_multi_get",
        json!({"pattern":"wiki/*/*.md"}),
    )
    .await
    .unwrap();
    assert_eq!(glob.metadata["count"], 2);
    assert!(glob.content.contains("Borrowing rules"));
}

#[tokio::test]
async fn query_filters_by_collection() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let wiki_only = call(&tools, ReadOnly, "wiki_query", json!({"query":"Borrowing"}))
        .await
        .unwrap();
    assert!(wiki_only.content.contains("ownership.md"));
    let none = call(
        &tools,
        ReadOnly,
        "wiki_query",
        json!({"query":"raw","collections":["wiki"]}),
    )
    .await
    .unwrap();
    assert!(!none.content.contains("sources/raw.md"));
    let sources = call(
        &tools,
        ReadOnly,
        "wiki_query",
        json!({"query":"raw","collections":["sources"]}),
    )
    .await
    .unwrap();
    assert!(sources.content.contains("sources/raw.md"));
    let missing = call(&tools, ReadOnly, "wiki_query", json!({})).await;
    assert!(matches!(
        missing,
        Err(crate::tools::ToolError::InvalidArguments(_))
    ));
}

#[tokio::test]
async fn graph_neighbors_reports_backlinks_and_outgoing() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let one = call(
        &tools,
        ReadOnly,
        "wiki_graph_neighbors",
        json!({"rel_path":"wiki/concepts/ownership.md"}),
    )
    .await
    .unwrap();
    let from_rust = one.metadata["backlinks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|edge| edge["source_rel_path"] == "wiki/entities/rust.md");
    assert!(from_rust, "{}", one.content);
    let all = call(&tools, ReadOnly, "wiki_graph_neighbors", json!({}))
        .await
        .unwrap();
    assert!(all.metadata["nodes"].is_array());
}

#[tokio::test]
async fn metadata_counts_frontmatter_keys_and_status_counts_files() {
    let (_dir, wiki) = fixture();
    seed(&wiki);
    let tools = wiki.tools();
    let meta = call(&tools, ReadOnly, "wiki_metadata", json!({}))
        .await
        .unwrap();
    let keys = meta.metadata["keys"].as_array().unwrap();
    let tags = keys.iter().find(|k| k["key"] == "tags").unwrap();
    assert!(tags["count"].as_u64().unwrap() >= 2);
    let status = call(&tools, ReadOnly, "wiki_status", json!({}))
        .await
        .unwrap();
    assert_eq!(status.metadata["sources"], 1);
    assert_eq!(status.metadata["pages"], 2);
    assert!(status.metadata["graph_links"].as_u64().unwrap() >= 1);
}
