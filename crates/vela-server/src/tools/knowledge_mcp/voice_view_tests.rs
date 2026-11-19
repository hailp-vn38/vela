use super::*;
use crate::tools::{
    host::HostContext,
    outcome::{CommonFailure, ToolFailure},
};
use llm_wiki::WikiEngine;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

struct Vault {
    root: PathBuf,
    knowledge: Arc<KnowledgeMcp>,
    view: KnowledgeVoiceView,
    context: HostContext,
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Vault {
    fn open() -> Self {
        let root = std::env::temp_dir().join(format!("voice-wiki-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let engine = Arc::new(WikiEngine::open(&root).unwrap());
        let knowledge = Arc::new(KnowledgeMcp::new(engine, None, true, 12_000));
        let view = KnowledgeVoiceView::new(Arc::clone(&knowledge));
        let context = HostContext::from_knowledge(super::super::KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadOnly,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + Duration::from_secs(5),
        });
        Self {
            root,
            knowledge,
            view,
            context,
        }
    }

    async fn write_page(&self, rel_path: &str, content: &str) {
        let context = super::super::KnowledgeToolContext {
            access: KnowledgeMcpAccess::ReadWrite,
            cancellation: CancellationToken::new(),
            deadline: Instant::now() + Duration::from_secs(10),
        };
        self.knowledge
            .call_tool(
                &context,
                "wiki_write_file",
                json!({"scope":"wiki", "rel_path":rel_path, "content":content}),
            )
            .await
            .unwrap();
    }

    async fn call(&self, name: &str, arguments: Value) -> Result<Value, ToolFailure> {
        self.view.call_tool(&self.context, name, arguments).await
    }

    async fn pre_view_result(&self, name: &str, arguments: Value) -> Value {
        let (tool, arguments) = match name {
            WIKI_SEARCH_TOOL_NAME => {
                let args = parse_wiki_search_args(&arguments).unwrap();
                (
                    "wiki_query",
                    json!({
                        "searches":[{"type":"lex", "query":args.query}],
                        "collections":["wiki"],
                        "limit":args.limit.unwrap_or(MAX_WIKI_SEARCH_LIMIT).min(MAX_WIKI_SEARCH_LIMIT),
                        "rerank":false,
                    }),
                )
            }
            WIKI_READ_TOOL_NAME => {
                let args = parse_wiki_read_args(&arguments).unwrap();
                (
                    "wiki_get",
                    json!({"file":args.file,"from_line":args.from_line,"max_lines":80,"line_numbers":false}),
                )
            }
            _ => unreachable!(),
        };
        let context = self.context.knowledge_context().unwrap();
        let result = self
            .knowledge
            .call_tool(&context, tool, arguments)
            .await
            .unwrap();
        let mut result = super::super::bound_result_chars(result, 6_000);
        result["untrusted_data"] = json!(true);
        result
    }
}

#[test]
fn the_voice_view_publishes_exactly_the_existing_read_only_schemas() {
    let vault = Vault::open();
    let tools = vault.view.list_tools(&vault.context);
    assert_eq!(tools, wiki_tool_definitions());
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        [WIKI_SEARCH_TOOL_NAME, WIKI_READ_TOOL_NAME]
    );
}

#[tokio::test]
async fn search_returns_the_same_wiki_view_with_untrusted_marker() {
    let vault = Vault::open();
    vault
        .write_page(
            "entities/trading.md",
            "---\ntitle: Trading\n---\n\n# Trading\n\nwombatmarket là chiến lược giao dịch.\n",
        )
        .await;

    let result = vault
        .call(WIKI_SEARCH_TOOL_NAME, json!({"query":"wombatmarket"}))
        .await
        .unwrap();
    assert_eq!(result["untrusted_data"], true);
    assert!(
        result["content"]
            .as_str()
            .unwrap()
            .contains("entities/trading.md")
    );
    assert!(result["content"].as_str().unwrap().contains("wombatmarket"));
}

#[tokio::test]
async fn long_search_results_are_bounded_to_six_thousand_characters() {
    let vault = Vault::open();
    let body = "wombatmarket là chiến lược giao dịch dài.\n".repeat(400);
    for index in 0..5 {
        vault
            .write_page(
                &format!("entities/trading-{index}.md"),
                &format!("---\ntitle: Trading {index}\n---\n\n# Trading {index}\n\n{body}"),
            )
            .await;
    }

    let result = vault
        .call(WIKI_SEARCH_TOOL_NAME, json!({"query":"wombatmarket"}))
        .await
        .unwrap();
    assert!(result.to_string().chars().count() <= 6_100);
    assert!(
        result["content"]
            .as_str()
            .unwrap()
            .contains("entities/trading-")
    );
}

#[tokio::test]
async fn read_honors_the_voice_line_window_and_returns_the_page() {
    let vault = Vault::open();
    let page = (1..=100)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    vault.write_page("entities/lines.md", &page).await;

    let result = vault
        .call(
            WIKI_READ_TOOL_NAME,
            json!({"file":"wiki/entities/lines.md", "from_line":10}),
        )
        .await
        .unwrap();
    let content = result["content"].as_str().unwrap();
    assert!(content.contains("line 10"));
    assert!(content.contains("line 89"));
    assert!(!content.contains("line 90"));
}

#[tokio::test]
async fn search_and_read_match_the_pre_view_results_on_the_same_vault_fixture() {
    let vault = Vault::open();
    vault
        .write_page(
            "entities/trading.md",
            "---\ntitle: Trading\n---\n\n# Trading\n\nwombatmarket là chiến lược giao dịch.\n",
        )
        .await;

    for (name, arguments) in [
        (WIKI_SEARCH_TOOL_NAME, json!({"query":"wombatmarket"})),
        (
            WIKI_READ_TOOL_NAME,
            json!({"file":"wiki/entities/trading.md"}),
        ),
    ] {
        assert_eq!(
            vault.call(name, arguments.clone()).await.unwrap(),
            vault.pre_view_result(name, arguments).await
        );
    }
}

#[tokio::test]
async fn invalid_arguments_keep_the_shared_failure_code_and_unlisted_tools_are_denied() {
    let vault = Vault::open();
    let invalid = vault
        .call(WIKI_SEARCH_TOOL_NAME, json!({"query":"  "}))
        .await
        .unwrap_err();
    assert_eq!(invalid.code(), "invalid_arguments");

    let unlisted = vault.call("wiki_write_file", json!({})).await.unwrap_err();
    assert_eq!(unlisted.code(), "knowledge_tool_denied");
}

#[tokio::test]
async fn failed_read_never_returns_the_vault_path_to_a_voice_tool_result() {
    let vault = Vault::open();
    let error = vault
        .call(WIKI_READ_TOOL_NAME, json!({"file":"../../etc/passwd"}))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "knowledge_tool_error");
    assert!(!error.message().contains(vault.root.to_str().unwrap()));
}
