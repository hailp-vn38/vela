//! Tool-level tests: each tool runs inside a real `Orchestrator` driven by a scripted gateway,
//! so `HostTool::execute` gets a genuine `ToolContext` and artifact store.

use std::sync::Arc;
use std::time::Duration;

use orchestrator_agent_rs::{
    AgentDefinition, AgentMode, CallerContext, HostTool, LlmBackend, LlmConfig, LlmProviderConfig,
    ModelRole, Orchestrator, OrchestratorConfig, ProviderAuth, RequestLimits, RunStatus,
    SecretString, test_support::ScriptedGateway,
};

use super::server_media_host_tools;
use crate::services::task_flow::agent_settings::CatalogMediaBackend;

mod artifact;
mod asr;
mod image;
mod tts;

pub(super) fn backend() -> Arc<CatalogMediaBackend> {
    Arc::new(CatalogMediaBackend::from_catalog(Vec::new()))
}

pub(super) fn media_tools() -> Vec<Arc<dyn HostTool>> {
    server_media_host_tools(&backend(), &std::env::temp_dir().join("media-tool-tests"))
}

/// Runs the scripted turn and returns `(tool_name, result_text)` for every tool result.
pub(super) async fn run_script(
    gateway: Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Vec<(String, String)> {
    let root = std::env::temp_dir().join(format!("media-tools-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&root).unwrap();
    let prompt = root.join("prompt.md");
    std::fs::write(&prompt, "test").unwrap();
    let allowed: Vec<String> = tools.iter().map(|t| t.descriptor().name).collect();
    let agent = AgentDefinition::new("root", "test", "test")
        .with_mode(AgentMode::Primary)
        .with_prompt_path(prompt)
        .with_allowed_tools(allowed);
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
        root.join("orchestrator"),
    ))
    .with_gateway(gateway.clone());
    for tool in tools {
        builder = builder.register_tool(tool);
    }
    let orchestrator = builder.build().await.unwrap();
    let caller = CallerContext::new("owner", "workspace");
    let session_id = orchestrator.create_session(&caller, "root").await.unwrap();
    let turn = orchestrator
        .submit(&caller, &session_id, "go".into())
        .await
        .unwrap();
    let result = tokio::time::timeout(Duration::from_secs(20), async {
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
    .expect("scripted turn should finish");
    assert_eq!(result.status, RunStatus::Completed);
    let out = gateway
        .requests()
        .into_iter()
        .flat_map(|request| request.messages)
        .filter(|m| m.role == ModelRole::Tool)
        .map(|m| (m.tool_name.unwrap_or_default(), m.text))
        .collect();
    orchestrator.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
    out
}

/// Last tool result text for `name`.
pub(super) fn result_of<'a>(results: &'a [(String, String)], name: &str) -> &'a str {
    results
        .iter()
        .rev()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.as_str())
        .unwrap_or_else(|| panic!("no result for {name}"))
}

#[test]
fn server_registers_exactly_the_six_media_tool_names() {
    let mut names: Vec<String> = media_tools().iter().map(|t| t.descriptor().name).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "artifact_create",
            "asr_transcribe",
            "image_create",
            "tts_synthesize",
            "video_concat",
            "video_create"
        ]
    );
    let mut declared: Vec<&str> = super::SERVER_MEDIA_TOOL_NAMES.to_vec();
    declared.sort();
    assert_eq!(declared, names);
}

#[test]
fn media_tools_declare_explicit_timeouts() {
    let tools = media_tools();
    let timeout = |name: &str| {
        tools
            .iter()
            .find(|t| t.descriptor().name == name)
            .unwrap()
            .timeout()
    };
    assert_eq!(timeout("image_create"), Some(Duration::from_secs(600)));
    assert_eq!(timeout("tts_synthesize"), Some(Duration::from_secs(600)));
    assert_eq!(timeout("artifact_create"), None);
}
