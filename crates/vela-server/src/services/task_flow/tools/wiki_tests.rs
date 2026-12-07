use ::wiki::{Wiki, WikiConfig};
use serde_json::json;

use super::super::test_support::ToolHarness;
use super::wiki_host_tools;

#[tokio::test]
async fn wiki_tools_apply_agent_access_even_to_mode_dependent_writes() {
    let dir = tempfile::tempdir().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(dir.path().join("vault")))
        .open()
        .unwrap();
    let baseline_schema = wiki.maintain().schema().unwrap();
    let write = json!({"mode":"write", "content": "# Writing conventions"});
    let reader = ToolHarness::open(
        &dir.path().join("reader"),
        "reader",
        wiki_host_tools(wiki.clone(), &["writer"], 4096),
    )
    .await;
    let result = reader.call("wiki_schema", write.clone()).await;
    assert!(result.contains("knowledge_tool_denied"), "{result}");
    assert_eq!(wiki.maintain().schema().unwrap(), baseline_schema);
    reader.close().await;

    let writer = ToolHarness::open(
        &dir.path().join("writer"),
        "writer",
        wiki_host_tools(wiki.clone(), &["writer"], 4096),
    )
    .await;
    writer.call("wiki_schema", write).await;
    assert_eq!(
        wiki.maintain().schema().unwrap().trim(),
        "# Writing conventions"
    );
    writer.close().await;
}

#[tokio::test]
async fn wiki_read_is_bounded_by_configured_context_limit() {
    let dir = tempfile::tempdir().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(dir.path().join("vault")))
        .open()
        .unwrap();
    let path = "wiki/entities/large.md";
    let body = format!(
        "HEAD MARKER\n{}\nTAIL MARKER\n",
        "wiki content ".repeat(900)
    );
    wiki.files().write(path, &body, None).unwrap();

    let reader = ToolHarness::open(
        &dir.path().join("orch"),
        "reader",
        wiki_host_tools(wiki, &[], 4096),
    )
    .await;
    let result = reader.call("wiki_get", json!({"file": path})).await;
    assert!(result.contains("HEAD MARKER"), "{result}");
    assert!(!result.contains("TAIL MARKER"));
    assert!(result.len() < 5_200, "result uses {} bytes", result.len());
    reader.close().await;
}
