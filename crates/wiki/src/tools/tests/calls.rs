use super::{call, fixture, mcp};
use crate::tools::Access::{ReadOnly, ReadWrite};
use serde_json::json;

#[tokio::test]
async fn calls_read_vault_status_and_apply_writes_through_the_wiki() {
    let (dir, wiki) = fixture();
    let tools = mcp(&wiki);
    let status = call(&tools, ReadOnly, "wiki_status", json!({}))
        .await
        .unwrap();
    assert_eq!(status.tool, "wiki_status");
    let write = call(
        &tools,
        ReadWrite,
        "wiki_write_file",
        json!({"scope":"wiki","rel_path":"concepts/mcp.md","content":"# MCP\n\nShared host."}),
    )
    .await
    .unwrap();
    assert!(write.content.contains("concepts/mcp.md"));
    assert!(dir.path().join("wiki/concepts/mcp.md").exists());
    let query = call(
        &tools,
        ReadOnly,
        "wiki_query",
        json!({"query": "Shared host"}),
    )
    .await
    .unwrap();
    assert!(query.content.contains("mcp.md"));
}

#[tokio::test]
async fn result_value_has_the_old_shape() {
    let (_dir, wiki) = fixture();
    let result = call(&wiki.tools(), ReadOnly, "wiki_status", json!({}))
        .await
        .unwrap();
    let value = result.to_value();
    assert_eq!(value["tool"], "wiki_status");
    assert!(value["content"].is_string());
    assert!(value["metadata"].is_object());
    assert!(value.get("truncated").is_none());
}

#[tokio::test]
async fn write_file_scope_sources_and_prefixed_paths() {
    let (dir, wiki) = fixture();
    let tools = wiki.tools();
    call(
        &tools,
        ReadWrite,
        "wiki_write_file",
        json!({"scope":"sources","rel_path":"sources/notes/a.md","content":"raw"}),
    )
    .await
    .unwrap();
    call(
        &tools,
        ReadWrite,
        "wiki_write_file",
        json!({"rel_path":"wiki/b.md","content":"b"}),
    )
    .await
    .unwrap();
    assert!(dir.path().join("sources/notes/a.md").exists());
    assert!(dir.path().join("wiki/b.md").exists());
    let bad = call(
        &tools,
        ReadWrite,
        "wiki_write_file",
        json!({"rel_path":"../x.md","content":"b"}),
    )
    .await;
    assert!(matches!(
        bad,
        Err(crate::tools::ToolError::InvalidArguments(_))
    ));
}

#[tokio::test]
async fn log_append_then_read_and_schema_round_trip() {
    let (_dir, wiki) = fixture();
    let tools = wiki.tools();
    call(
        &tools,
        ReadWrite,
        "wiki_log",
        json!({"mode":"append","action":"update","title":"Edited","details":["one"]}),
    )
    .await
    .unwrap();
    let log = call(&tools, ReadOnly, "wiki_log", json!({"limit": 5}))
        .await
        .unwrap();
    assert_eq!(log.metadata["count"], 1);
    assert!(log.content.contains("Edited"));
    call(
        &tools,
        ReadWrite,
        "wiki_schema",
        json!({"mode":"write","content":"# Rules\n"}),
    )
    .await
    .unwrap();
    let schema = call(&tools, ReadOnly, "wiki_schema", json!({}))
        .await
        .unwrap();
    assert!(schema.content.contains("# Rules"));
}

#[tokio::test]
async fn lint_reports_uningested_sources() {
    let (_dir, wiki) = fixture();
    wiki.files().write("sources/a.md", "raw", None).unwrap();
    let lint = call(&wiki.tools(), ReadOnly, "wiki_lint", json!({}))
        .await
        .unwrap();
    assert_eq!(lint.metadata["is_healthy"], false);
    assert!(lint.content.contains("sources/a.md"));
}
