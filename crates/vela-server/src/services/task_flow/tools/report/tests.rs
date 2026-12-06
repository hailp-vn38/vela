use std::{path::PathBuf, time::Duration};

use orchestrator_agent_rs::{
    AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig, ModelRole,
    Orchestrator, OrchestratorConfig, ProviderAuth, RequestLimits, RunStatus, SecretString,
    ToolEffect, test_support::ScriptedGateway,
};
use serde_json::json;

use super::report_host_tools;

#[test]
fn report_tools_keep_names_and_effects() {
    let described: Vec<_> = report_host_tools("unused")
        .iter()
        .map(|t| {
            let d = t.descriptor();
            (d.name, d.effect)
        })
        .collect();
    assert_eq!(
        described,
        vec![
            ("markdown_create".to_string(), ToolEffect::Mutating),
            ("markdown_read".to_string(), ToolEffect::ReadOnly),
        ]
    );
}

struct TestRoot(PathBuf);

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn markdown_create_then_read_round_trips_through_reports_dir() {
    let root = TestRoot(
        std::env::temp_dir().join(format!("report-tools-{}", uuid::Uuid::new_v4().simple())),
    );
    std::fs::create_dir_all(&root.0).unwrap();
    let prompt = root.0.join("prompt.md");
    std::fs::write(&prompt, "test").unwrap();
    let reports = root.0.join("reports");

    let gateway = ScriptedGateway::new();
    gateway.push_tool_calls(
        "",
        vec![(
            "c1",
            "markdown_create",
            json!({"filename": "Daily Report.md", "title": "Hello", "markdown_body": "body text"}),
        )],
    );
    gateway.push_tool_calls(
        "",
        vec![("c2", "markdown_read", json!({"filename": "daily-report"}))],
    );
    gateway.push_text("done");

    let agent = AgentDefinition::new("root", "test", "test")
        .with_mode(AgentMode::Primary)
        .with_prompt_path(prompt)
        .with_allowed_tools(["markdown_create", "markdown_read"]);
    let mut builder = Orchestrator::builder(OrchestratorConfig::new(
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
    .with_gateway(gateway.clone());
    for tool in report_host_tools(&reports) {
        builder = builder.register_tool(tool);
    }
    let orchestrator = builder.build().await.unwrap();

    let caller = CallerContext::new("owner", "workspace");
    let session_id = orchestrator.create_session(&caller, "root").await.unwrap();
    let turn = orchestrator
        .submit(&caller, &session_id, "write".into())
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
    .expect("turn should finish");
    assert_eq!(result.status, RunStatus::Completed);

    assert_eq!(
        std::fs::read_to_string(reports.join("daily-report.md")).unwrap(),
        "# Hello\n\nbody text\n"
    );
    let read = gateway
        .requests()
        .into_iter()
        .flat_map(|r| r.messages)
        .find(|m| m.role == ModelRole::Tool && m.tool_name.as_deref() == Some("markdown_read"))
        .expect("read result");
    assert!(read.text.contains("body text"));
    orchestrator.shutdown().await.unwrap();
}
