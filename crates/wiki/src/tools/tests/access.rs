use super::{call, fixture, mcp, open};
use crate::tools::{Access, CallCtx, Policy, ToolError};
use serde_json::json;

#[tokio::test]
async fn read_only_access_cannot_call_write_tools() {
    let (_dir, wiki) = fixture();
    let result = call(
        &wiki.tools(),
        Access::ReadOnly,
        "wiki_write_file",
        json!({"rel_path": "a.md", "content": "x"}),
    )
    .await;
    assert_eq!(result, Err(ToolError::Denied));
}

#[tokio::test]
async fn read_only_access_cannot_append_log_or_write_schema() {
    let (_dir, wiki) = fixture();
    let tools = wiki.tools();
    let append = json!({"mode": "append", "title": "t"});
    let write = json!({"mode": "write", "content": "x"});
    assert_eq!(
        call(&tools, Access::ReadOnly, "wiki_log", append).await,
        Err(ToolError::Denied)
    );
    assert_eq!(
        call(&tools, Access::ReadOnly, "wiki_schema", write).await,
        Err(ToolError::Denied)
    );
}

#[tokio::test]
async fn policy_without_writes_denies_read_write_access() {
    let (_dir, wiki) = fixture();
    let tools = wiki.tools().with_policy(Policy {
        allow_write: false,
        ..Policy::agent_default()
    });
    let result = call(
        &tools,
        Access::ReadWrite,
        "wiki_write_file",
        json!({"rel_path": "a.md", "content": "x"}),
    )
    .await;
    assert_eq!(result, Err(ToolError::Denied));
}

#[tokio::test]
async fn unknown_and_hidden_tools_are_denied() {
    let (_dir, wiki) = fixture();
    let mut policy = Policy::agent_default();
    policy.hidden.insert("wiki_status");
    let tools = wiki.tools().with_policy(policy);
    let status = call(&tools, Access::ReadWrite, "wiki_status", json!({})).await;
    let nope = call(&tools, Access::ReadWrite, "wiki_nope", json!({})).await;
    assert_eq!(status, Err(ToolError::Denied));
    assert_eq!(nope, Err(ToolError::Denied));
}

#[tokio::test]
async fn non_object_arguments_are_invalid() {
    let (_dir, wiki) = fixture();
    let result = call(&wiki.tools(), Access::ReadOnly, "wiki_status", json!([1])).await;
    assert!(matches!(result, Err(ToolError::InvalidArguments(_))));
}

#[tokio::test]
async fn write_through_a_reader_vault_returns_read_only() {
    let (dir, _writer) = fixture();
    let reader = open(&dir);
    assert!(!reader.is_writable());
    let result = call(
        &mcp(&reader),
        Access::ReadWrite,
        "wiki_write_file",
        json!({"scope": "wiki", "rel_path": "locked.md", "content": "# Locked"}),
    )
    .await;
    assert_eq!(result, Err(ToolError::ReadOnly));
}

#[tokio::test]
async fn cancelled_call_returns_cancelled() {
    let (_dir, wiki) = fixture();
    let ctx = CallCtx::new(Access::ReadOnly);
    ctx.cancel.cancel();
    let status = wiki.tools().call(&ctx, "wiki_status", json!({})).await;
    let tree = wiki.tools().call(&ctx, "wiki_tree", json!({})).await;
    assert_eq!(status, Err(ToolError::Cancelled));
    assert_eq!(tree, Err(ToolError::Cancelled));
}

#[test]
fn error_strings_match_the_old_tool_host() {
    assert_eq!(ToolError::Denied.to_string(), "knowledge_tool_denied");
    assert_eq!(
        ToolError::Unavailable.to_string(),
        "knowledge_tool_unavailable"
    );
    assert_eq!(ToolError::Cancelled.to_string(), "knowledge_tool_cancelled");
    assert_eq!(ToolError::Timeout.to_string(), "knowledge_tool_timeout");
    assert_eq!(
        ToolError::ReadOnly.to_string(),
        "knowledge vault is read-only"
    );
    assert_eq!(
        ToolError::InvalidArguments("x".into()).to_string(),
        "invalid_arguments: x"
    );
    assert_eq!(
        ToolError::ExecutionFailed("x".into()).to_string(),
        "knowledge_tool_error: x"
    );
}
