use rmcp::{ServiceExt, model::CallToolRequestParams, transport::child_process::TokioChildProcess};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::process::Command;
use wiki::{Access, CallCtx, SearchMode, SearchQuery, Wiki, WikiConfig};

fn command(root: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wiki-mcp"));
    command.arg("--vault").arg(root.path()).arg("--allow-write");
    command
}

fn arguments(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    value.as_object().unwrap().clone()
}

fn is_read_only_error(result: &rmcp::model::CallToolResult) -> bool {
    result.is_error.unwrap_or(false)
        && result.content.iter().any(|block| {
            block
                .as_text()
                .is_some_and(|text| text.text.contains("read-only"))
        })
}

const TOOLS: [&str; 15] = [
    "wiki_tree",
    "wiki_query",
    "wiki_get",
    "wiki_multi_get",
    "wiki_metadata",
    "wiki_status",
    "wiki_graph_neighbors",
    "wiki_lint",
    "wiki_log",
    "wiki_schema",
    "wiki_write_file",
    "wiki_patch_file",
    "wiki_delete_file",
    "wiki_ingest_source",
    "wiki_file_synthesis",
];

#[tokio::test]
async fn list_tools_returns_the_whole_catalog_and_status_works() {
    let root = TempDir::new().unwrap();
    let client = ().serve(TokioChildProcess::new(command(&root)).unwrap()).await.unwrap();

    let mut names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    let mut expected: Vec<String> = TOOLS.iter().map(|n| n.to_string()).collect();
    expected.sort();
    assert_eq!(names, expected);

    let result = client
        .call_tool(CallToolRequestParams::new("wiki_status"))
        .await
        .unwrap();
    assert!(!result.is_error.unwrap_or(false));
    assert_eq!(result.structured_content.unwrap()["tool"], "wiki_status");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn reads_stay_available_and_writes_report_read_only_when_another_process_is_the_writer() {
    let root = TempDir::new().unwrap();
    let app = Wiki::builder(WikiConfig::new(root.path())).open().unwrap();
    assert!(app.is_writable());
    app.tools()
        .call(
            &CallCtx::new(Access::ReadWrite),
            "wiki_write_file",
            serde_json::json!({"scope": "wiki", "rel_path": "app-write.md", "content": "# App writer\n"}),
        )
        .await
        .unwrap();

    let client = ().serve(TokioChildProcess::new(command(&root)).unwrap()).await.unwrap();
    let status = client
        .call_tool(CallToolRequestParams::new("wiki_status"))
        .await
        .unwrap();
    assert!(!status.is_error.unwrap_or(false));

    let write = client
        .call_tool(CallToolRequestParams::new("wiki_write_file").with_arguments(arguments(
            serde_json::json!({"scope": "wiki", "rel_path": "notes/blocked.md", "content": "# Blocked"}),
        )))
        .await
        .unwrap();
    assert!(is_read_only_error(&write));
    assert!(root.path().join("wiki/app-write.md").exists());
    assert!(!root.path().join("wiki/notes/blocked.md").exists());
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn concurrent_writers_keep_the_index_whole_and_only_the_lockless_one_is_read_only() {
    let root = TempDir::new().unwrap();
    let app = Arc::new(Wiki::builder(WikiConfig::new(root.path())).open().unwrap());
    assert!(app.is_writable());
    let client = ().serve(TokioChildProcess::new(command(&root)).unwrap()).await.unwrap();

    const WRITES: usize = 12;
    let app_writes = {
        let app = app.clone();
        tokio::task::spawn_blocking(move || {
            (0..WRITES)
                .map(|n| {
                    app.files().write(
                        &format!("wiki/app/page-{n}.md"),
                        &format!("# App page {n}\n\nconcurrentmarker{n}"),
                        None,
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let mcp_writes = async {
        let mut results = Vec::new();
        for n in 0..WRITES {
            results.push(
                client
                    .call_tool(
                        CallToolRequestParams::new("wiki_write_file").with_arguments(arguments(
                            serde_json::json!({
                                "scope": "wiki",
                                "rel_path": format!("mcp/page-{n}.md"),
                                "content": format!("# MCP page {n}"),
                            }),
                        )),
                    )
                    .await
                    .unwrap(),
            );
        }
        results
    };
    let (app_writes, mcp_writes) = tokio::join!(app_writes, mcp_writes);

    assert!(app_writes.unwrap().iter().all(Result::is_ok));
    assert!(mcp_writes.iter().all(is_read_only_error));
    assert!(!root.path().join("wiki/mcp").exists());
    client.cancel().await.unwrap();
    drop(app);

    let reopened = Wiki::builder(WikiConfig::new(root.path())).open().unwrap();
    for n in 0..WRITES {
        let hits = reopened
            .search()
            .run(
                &SearchQuery::new(format!("concurrentmarker{n}")),
                SearchMode::Hybrid,
            )
            .unwrap();
        assert!(
            hits.iter()
                .any(|hit| hit.path == format!("wiki/app/page-{n}.md")),
            "index lost app page {n}"
        );
    }
}
