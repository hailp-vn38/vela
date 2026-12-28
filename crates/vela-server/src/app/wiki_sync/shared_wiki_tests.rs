//! The process opens one writable `Wiki`, shared by Knowledge MCP and Git sync.

use crate::providers::ProviderSet;
use crate::{
    app::AppState,
    config::AppConfig,
    tools::knowledge_mcp::{KnowledgeMcpAccess, KnowledgeToolContext},
};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use wiki::{Wiki, WikiConfig};

fn state_with_vault(root: &std::path::Path) -> AppState {
    let mut config: AppConfig = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
"#,
    )
    .unwrap();
    config.wiki.enabled = true;
    config.wiki.vault_dir = root.to_path_buf();
    config.orchestrator.store_dir = root.join("store");
    AppState::from_provider_set(config, Arc::new(ProviderSet::unavailable()))
}

#[tokio::test]
async fn knowledge_mcp_and_sync_share_the_one_writable_wiki() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let state = state_with_vault(&root);

    let opener = state.clone();
    let wiki = tokio::task::spawn_blocking(move || opener.get_or_init_wiki())
        .await
        .unwrap()
        .expect("the wiki opens");
    assert!(wiki.is_writable());

    // MCP and sync both reach the same handle, so no second writer is opened.
    let mcp = state.get_or_init_knowledge_mcp().expect("knowledge mcp");
    let context = KnowledgeToolContext {
        access: KnowledgeMcpAccess::ReadWrite,
        cancellation: CancellationToken::new(),
        deadline: Instant::now() + Duration::from_secs(10),
    };
    mcp.call_tool(
        &context,
        "wiki_write_file",
        json!({"scope": "wiki", "rel_path": "entities/shared.md", "content": "# Shared\n"}),
    )
    .await
    .expect("MCP writes through the shared writer");
    assert!(wiki.files().exists("wiki/entities/shared.md").unwrap());
    wiki.sync()
        .configure(wiki::SyncConfig::default())
        .expect("sync configures on the same handle");

    let again = state.get_or_init_wiki().expect("second call");
    assert!(again.is_writable());
    // A second `Wiki` on this root would be a reader: the lock has one owner.
    let other = Wiki::builder(WikiConfig::new(&root)).open().unwrap();
    assert!(!other.is_writable());
}

#[test]
fn concurrent_first_opens_share_one_writable_wiki() {
    let temp = tempfile::tempdir().unwrap();
    let state = state_with_vault(&temp.path().join("vault"));

    let barrier = Arc::new(std::sync::Barrier::new(8));
    let opened: Vec<Wiki> = (0..8)
        .map(|_| {
            let state = state.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                state.get_or_init_wiki().expect("the wiki opens")
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();

    assert!(opened.iter().all(Wiki::is_writable));
    assert!(state.get_or_init_wiki().unwrap().is_writable());
}

#[test]
fn the_configured_template_applies_to_a_new_vault_only() {
    let temp = tempfile::tempdir().unwrap();
    let open = |name: &str, sync: bool| {
        let root = temp.path().join(name);
        let mut state = state_with_vault(&root);
        let config = Arc::make_mut(&mut state.config);
        config.wiki.template = wiki::TemplateId::Business;
        if sync {
            config.wiki.sync.enabled = true;
            state.knowledge.sync = Arc::new(super::WikiSyncControl::new(
                &config.wiki.sync,
                &super::sync_dir(&root),
            ));
        }
        state.get_or_init_wiki().expect("the wiki opens");
        std::fs::read_to_string(root.join("SCHEMA.md")).ok()
    };

    let schema = open("new", false).expect("a new vault gets SCHEMA.md");
    assert!(schema.starts_with("# Wiki Schema — Business"));

    std::fs::create_dir_all(temp.path().join("existing/wiki")).unwrap();
    assert_eq!(open("existing", false), None);
    assert_eq!(open("synced", true), None);
}
