use rmcp::{ServiceExt, model::CallToolRequestParams, transport::child_process::TokioChildProcess};
use std::{sync::Arc, time::Duration};
use tempfile::TempDir;
use tokio::process::Command;
use wiki_core::{Vault, VaultConfig};
use wiki_mcp::{Access, CallCtx, Policy, ToolHost};

fn command(root: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wiki-mcp"));
    command.arg("--vault").arg(root.path()).arg("--allow-write");
    command
}

#[tokio::test]
async fn direct_stdio_initializes_lists_tools_and_calls_status() {
    let root = TempDir::new().unwrap();
    let transport = TokioChildProcess::new(command(&root)).unwrap();
    let client = ().serve(transport).await.unwrap();

    let tools = client.list_all_tools().await.unwrap();
    assert!(tools.iter().any(|tool| tool.name == "wiki_status"));
    assert!(tools.iter().any(|tool| tool.name == "wiki_write_file"));

    let result = client
        .call_tool(CallToolRequestParams::new("wiki_status"))
        .await
        .unwrap();
    assert!(!result.is_error.unwrap_or(false));
    let status = result.structured_content.unwrap();
    assert_eq!(status["tool"], "wiki_status");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn direct_stdio_keeps_reads_available_and_reports_read_only_writes() {
    let root = TempDir::new().unwrap();
    let writer = Arc::new(Vault::open(VaultConfig::new(root.path())).unwrap());
    assert!(writer.is_writable());
    let app_host = ToolHost::new(writer, Policy::default());
    app_host
        .call(
            CallCtx {
                access: Access::ReadWrite,
                cancel: tokio_util::sync::CancellationToken::new(),
                deadline: tokio::time::Instant::now() + Duration::from_secs(30),
            },
            "wiki_write_file",
            serde_json::json!({
                "scope": "wiki",
                "rel_path": "app-write.md",
                "content": "# App writer\n"
            }),
        )
        .await
        .unwrap();

    let transport = TokioChildProcess::new(command(&root)).unwrap();
    let client = ().serve(transport).await.unwrap();
    let status = client
        .call_tool(CallToolRequestParams::new("wiki_status"))
        .await
        .unwrap();
    assert!(!status.is_error.unwrap_or(false));

    let write = client
        .call_tool(
            CallToolRequestParams::new("wiki_write_file").with_arguments(
                serde_json::json!({
                    "scope": "wiki",
                    "rel_path": "notes/blocked.md",
                    "content": "# Blocked",
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .unwrap();
    assert!(write.is_error.unwrap_or(false));
    assert!(write.content.iter().any(|block| {
        block
            .as_text()
            .is_some_and(|text| text.text.contains("read-only"))
    }));
    assert!(root.path().join("wiki/app-write.md").exists());
    assert!(root.path().join("wiki/index.md").exists());
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn concurrent_writers_keep_the_index_whole_and_only_the_lockless_one_is_read_only() {
    let root = TempDir::new().unwrap();
    let app = Arc::new(Vault::open(VaultConfig::new(root.path())).unwrap());
    assert!(app.is_writable());
    let client = ().serve(TokioChildProcess::new(command(&root)).unwrap()).await.unwrap();

    const WRITES: usize = 12;
    let app_writes = {
        let app = app.clone();
        tokio::task::spawn_blocking(move || {
            (0..WRITES)
                .map(|n| {
                    app.apply(wiki_core::Change::Write {
                        path: wiki_core::DocPath::parse(
                            wiki_core::Scope::Wiki,
                            format!("app/page-{n}.md"),
                        )
                        .unwrap(),
                        content: format!("# App page {n}\n\nconcurrentmarker{n}"),
                        expect: None,
                    })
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
                        CallToolRequestParams::new("wiki_write_file").with_arguments(
                            serde_json::json!({
                                "scope": "wiki",
                                "rel_path": format!("mcp/page-{n}.md"),
                                "content": format!("# MCP page {n}"),
                            })
                            .as_object()
                            .unwrap()
                            .clone(),
                        ),
                    )
                    .await
                    .unwrap(),
            );
        }
        results
    };
    let (app_writes, mcp_writes) = tokio::join!(app_writes, mcp_writes);

    assert!(app_writes.unwrap().iter().all(Result::is_ok));
    assert!(mcp_writes.iter().all(|result| {
        result.is_error.unwrap_or(false)
            && result.content.iter().any(|block| {
                block
                    .as_text()
                    .is_some_and(|text| text.text.contains("read-only"))
            })
    }));
    assert!(!root.path().join("wiki/mcp").exists());
    client.cancel().await.unwrap();
    drop(app);

    // Reopen from disk: the index holds every app page and nothing else broke.
    let reopened = Vault::open(VaultConfig::new(root.path())).unwrap();
    for n in 0..WRITES {
        let marker = format!("concurrentmarker{n}");
        assert!(
            reopened
                .search(&marker)
                .unwrap()
                .iter()
                .any(|hit| hit.path == format!("wiki/app/page-{n}.md")),
            "index lost app page {n}"
        );
    }
    let index_md = std::fs::read_to_string(root.path().join("wiki/index.md")).unwrap();
    assert!((0..WRITES).all(|n| index_md.contains(&format!("page-{n}"))));
}
