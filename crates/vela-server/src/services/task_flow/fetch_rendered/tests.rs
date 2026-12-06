use std::{path::PathBuf, sync::Arc, time::Duration};

use orchestrator_agent_rs::{
    AgentDefinition, AgentMode, CallerContext, HostTool, LlmBackend, LlmConfig, LlmProviderConfig,
    ModelRole, Orchestrator, OrchestratorConfig, ProviderAuth, RequestLimits, RunStatus,
    SecretString, test_support::ScriptedGateway,
};
use serde_json::json;

use super::FetchRenderedHtmlTool;
use crate::browser::{
    PageLoad,
    testing::{FakeBrowser, FakeCall},
};
use crate::services::task_flow::tools::{HtmlTool, HtmlToolKind, HtmlWorkspace};

#[test]
fn fetch_rendered_tool_is_read_only_and_reports_missing_browser_clearly() {
    let tool = FetchRenderedHtmlTool::new(
        Arc::new(FakeBrowser::new()),
        Arc::new(HtmlWorkspace::new("unused")),
    );
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.name, "fetch_rendered_html");
    assert_eq!(
        descriptor.effect,
        orchestrator_agent_rs::ToolEffect::ReadOnly
    );
    assert!(descriptor.description.contains("no raw-fetch fallback"));

    let error = super::crawl_tool_error(crate::browser::crawl::CrawlError::Unavailable(
        "test config".into(),
    ));
    assert_eq!(error.code, "BROWSER_UNAVAILABLE");
    assert!(error.message.contains("test config"));
}

#[test]
fn rendered_tool_is_available_to_every_existing_web_fetch_agent_list() {
    for agent_id in ["source_collector", "wiki_researcher"] {
        let agent = crate::services::task_flow::agent_settings::find_agent_spec(agent_id)
            .expect("web fetch agent");
        assert!(agent.available_tools.contains(&"fetch_rendered_html"));
        assert!(agent.default_allowed_tools.contains(&"fetch_rendered_html"));
    }
    assert!(
        crate::services::task_flow::agent_settings::CUSTOM_DAILY_SUBAGENT_TOOLS
            .contains(&"fetch_rendered_html")
    );
}

struct TestRoot(PathBuf);

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "fetch-rendered-html-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn fetch_rendered_tool_caches_html_for_same_url_extractor_and_publishes_artifact() {
    let root = TestRoot::new();
    let prompt = root.0.join("prompt.md");
    std::fs::write(&prompt, "test").unwrap();
    let url = "https://8.8.8.8/rendered";
    let html = "<html><head><title>Rendered page</title></head><body><article><h1>Rendered title</h1><p>Rendered article paragraph.</p></article></body></html>";

    let browser = FakeBrowser::new();
    browser.set_navigate_result(Ok(PageLoad {
        http_status: Some(200),
        final_url: url.into(),
    }));
    browser.set_evaluate_json_result(Ok(json!(html)));
    let workspace = Arc::new(HtmlWorkspace::new(root.0.join("html")));
    let rendered_tool: Arc<dyn HostTool> = Arc::new(FetchRenderedHtmlTool::new(
        Arc::new(browser.clone()),
        Arc::clone(&workspace),
    ));
    let extractor: Arc<dyn HostTool> =
        HtmlTool::new(Arc::clone(&workspace), HtmlToolKind::ExtractArticle);
    let gateway = ScriptedGateway::new();
    gateway.push_tool_calls(
        "",
        vec![("rendered-call", "fetch_rendered_html", json!({"url": url}))],
    );
    gateway.push_tool_calls(
        "",
        vec![("extract-call", "html_extract_article", json!({"url": url}))],
    );
    gateway.push_text("done");

    let agent = AgentDefinition::new("root", "test", "test")
        .with_mode(AgentMode::Primary)
        .with_prompt_path(prompt)
        .with_allowed_tools(["fetch_rendered_html", "html_extract_article"]);
    let orchestrator = Orchestrator::builder(OrchestratorConfig::new(
        LlmConfig {
            providers: vec![LlmProviderConfig {
                id: "test".into(),
                backend: LlmBackend::OpenAi,
                endpoint: None,
                auth: ProviderAuth::ApiKey(SecretString::new("test")),
                limits: RequestLimits::uniform(Duration::from_secs(5)),
            }],
        },
        vec![agent],
        root.0.join("orchestrator"),
    ))
    .with_gateway(gateway.clone())
    .register_tool(rendered_tool)
    .register_tool(extractor)
    .build()
    .await
    .unwrap();

    let caller = CallerContext::new("owner", "workspace");
    let session_id = orchestrator.create_session(&caller, "root").await.unwrap();
    let turn = orchestrator
        .submit(&caller, &session_id, "render and extract".into())
        .await
        .unwrap();
    let result = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let result = orchestrator
                .result(&caller, &session_id, &turn.turn_id)
                .await
                .unwrap();
            if result.status != RunStatus::Running {
                break result;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("tool turn should finish");
    assert_eq!(result.status, RunStatus::Completed);

    let tool_messages = gateway
        .requests()
        .into_iter()
        .flat_map(|request| request.messages)
        .filter(|message| message.role == ModelRole::Tool)
        .collect::<Vec<_>>();
    let rendered_result = tool_messages
        .iter()
        .find(|message| message.tool_name.as_deref() == Some("fetch_rendered_html"))
        .expect("rendered tool result");
    assert!(rendered_result.text.contains("artifact_id"));
    let extracted = tool_messages
        .iter()
        .find(|message| message.tool_name.as_deref() == Some("html_extract_article"))
        .expect("extractor result");
    assert!(extracted.text.contains("Rendered title"));
    assert!(extracted.text.contains("Rendered article paragraph"));
    assert_eq!(
        browser
            .calls()
            .iter()
            .filter(|call| matches!(call, FakeCall::OpenSession { .. }))
            .count(),
        1
    );
    assert!(matches!(browser.calls().last(), Some(FakeCall::Close)));

    orchestrator.shutdown().await.unwrap();
}
