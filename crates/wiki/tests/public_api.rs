//! Compile-and-call check of the public surface a server relies on.
use std::sync::Arc;
use tempfile::TempDir;
use wiki::test_support::ScriptedRemote;
use wiki::{
    Access, CallCtx, EmbeddingProvider, LocalNgramEmbedder, Policy, ReadBudget, SearchMode,
    SearchQuery, TemplateId, VaultRemote, Wiki, WikiConfig, fold_vietnamese, parse_frontmatter,
    slugify,
};

#[tokio::test]
async fn every_handle_can_be_used_once() {
    let dir = TempDir::new().unwrap();
    let remote: Arc<dyn VaultRemote> = Arc::new(ScriptedRemote::default());
    let embedder: Arc<dyn EmbeddingProvider> = Arc::new(LocalNgramEmbedder::default());
    let wiki = Wiki::builder(WikiConfig::new(dir.path()))
        .remote(remote)
        .embedder(embedder)
        .open()
        .unwrap();

    wiki.files()
        .write("wiki/a.md", "# A\n\n[[b]]\n", None)
        .unwrap();
    wiki.search()
        .run(&SearchQuery::new("A"), SearchMode::Hybrid)
        .unwrap();
    wiki.graph().data(None).unwrap();
    wiki.maintain().refresh().unwrap();
    wiki.maintain().apply_template(TemplateId::General).ok();
    let _status = wiki.sync().status();
    let _events = wiki.subscribe();

    let tools = wiki.tools().with_policy(Policy::agent_default());
    let specs = tools.definitions();
    assert!(!specs.is_empty());
    let ctx = CallCtx {
        budget: ReadBudget::for_context_limit(32_000),
        ..CallCtx::new(Access::ReadOnly)
    };
    let result = tools
        .call(&ctx, "wiki_status", serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(result.tool, "wiki_status");

    assert_eq!(slugify("Hello World", 40), "hello-world");
    assert_eq!(fold_vietnamese('đ'), 'd');
    assert!(
        parse_frontmatter("---\ntitle: T\n---\nbody")
            .title
            .is_some()
    );
}
