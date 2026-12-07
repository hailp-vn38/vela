//! M0 gate: wiring and configuration contract of `build()` (ported from the old crate's
//! `m0_library_shell`). Provider and secret checks of the old config no longer exist: providers
//! come from the `ModelGateway` (see `provider_runtime.rs`).
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, ConfigReason, ErrorCode, HostTool, Orchestrator,
    OrchestratorConfig, OrchestratorError, ToolContext, ToolDescriptor, ToolEffect, ToolError,
    ToolOutcome,
};
use std::sync::Arc;

type Case = (Box<dyn Fn(&mut Vec<AgentDefinition>)>, ConfigReason);

struct FakeTool {
    name: String,
    schema: serde_json::Value,
}

impl FakeTool {
    fn ok(name: &str) -> Arc<dyn HostTool> {
        Self::with_schema(
            name,
            serde_json::json!({
                "type": "object",
                "properties": { "q": { "type": "string" } },
                "required": ["q"]
            }),
        )
    }

    fn with_schema(name: &str, schema: serde_json::Value) -> Arc<dyn HostTool> {
        Arc::new(Self {
            name: name.into(),
            schema,
        })
    }
}

#[async_trait::async_trait]
impl HostTool for FakeTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: self.name.clone(),
            description: "fake".into(),
            input_schema: self.schema.clone(),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(
        &self,
        _context: ToolContext,
        _args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        unreachable!("M0 never dispatches tools")
    }
}

fn agent(id: &str, provider: &str) -> AgentDefinition {
    AgentDefinition::new(id, provider, "model-x").with_instructions("You are root.")
}

fn root() -> AgentDefinition {
    agent("root", "fake").with_mode(AgentMode::Primary)
}

async fn build(
    agents: Vec<AgentDefinition>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Result<Orchestrator, OrchestratorError> {
    let dir = tempfile::tempdir().unwrap().keep();
    Orchestrator::builder(OrchestratorConfig::new(dir.join("store")))
        .gateway(ScriptedGateway::new())
        .agents(agents)
        .host_tools(tools)
        .build()
        .await
}

async fn reason(agents: Vec<AgentDefinition>, tools: Vec<Arc<dyn HostTool>>) -> OrchestratorError {
    match build(agents, tools).await {
        Ok(_) => panic!("expected build to fail"),
        Err(e) => e,
    }
}

#[tokio::test]
async fn at46_valid_wiring_builds_without_remote_calls() {
    let helper = agent("helper", "fake")
        .with_mode(AgentMode::Subagent)
        .with_allowed_tools(["subagent", "skill", "read_file"]);
    let o = build(vec![root(), helper], vec![FakeTool::ok("read_file")])
        .await
        .unwrap();
    assert_eq!(o.agents().ids(), vec!["helper", "root"]);
    let defs = o.agents().definitions();
    assert_eq!(
        defs.iter().find(|d| d.id == "helper").unwrap().provider_id,
        "fake"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_invalid_agents_with_codes() {
    let cases: Vec<Case> = vec![
        (Box::new(|a| a.clear()), ConfigReason::NoAgents),
        (
            Box::new(|a| a.push(agent("root", "fake"))),
            ConfigReason::DuplicateAgentId,
        ),
        (
            Box::new(|a| a[0].id = String::new()),
            ConfigReason::EmptyAgentId,
        ),
        (
            Box::new(|a| a[0].provider_id = "missing".into()),
            ConfigReason::UnknownProvider,
        ),
        (
            Box::new(|a| a[0].model_id = " ".into()),
            ConfigReason::EmptyModelId,
        ),
        (
            Box::new(|a| a[0].steps = Some(0)),
            ConfigReason::InvalidSteps,
        ),
        (
            Box::new(|a| a[0].allowed_tools = vec!["nope".into()]),
            ConfigReason::UnknownTool,
        ),
    ];
    for (mutate, expected) in cases {
        let mut agents = vec![root()];
        mutate(&mut agents);
        let e = reason(agents, vec![]).await;
        assert_eq!(e.code(), ErrorCode::InvalidInput);
        assert_eq!(e.reason(), Some(expected), "{e}");
    }
}

#[tokio::test]
async fn build_rejects_unknown_provider() {
    let e = reason(vec![agent("root", "not-in-gateway")], vec![]).await;
    assert_eq!(e.reason(), Some(ConfigReason::UnknownProvider));
    assert!(
        e.to_string().contains("root"),
        "the error names the agent: {e}"
    );
    assert!(
        e.to_string().contains("not-in-gateway"),
        "the error names the provider: {e}"
    );
}

#[tokio::test]
async fn build_rejects_unknown_tool() {
    let e = reason(
        vec![root().with_allowed_tools(["ghost_tool"])],
        vec![FakeTool::ok("real")],
    )
    .await;
    assert_eq!(e.reason(), Some(ConfigReason::UnknownTool));
    assert!(
        e.to_string().contains("root"),
        "the error names the agent: {e}"
    );
    assert!(
        e.to_string().contains("ghost_tool"),
        "the error names the tool: {e}"
    );
    // Built-in tools and registered host tools are accepted.
    let o = build(
        vec![root().with_allowed_tools(["subagent", "skill", "real"])],
        vec![FakeTool::ok("real")],
    )
    .await
    .unwrap();
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_bad_tools_with_codes() {
    let e = reason(vec![root()], vec![FakeTool::ok("dup"), FakeTool::ok("dup")]).await;
    assert_eq!(e.reason(), Some(ConfigReason::DuplicateTool));

    for reserved in ["subagent", "skill"] {
        let e = reason(vec![root()], vec![FakeTool::ok(reserved)]).await;
        assert_eq!(e.reason(), Some(ConfigReason::ReservedToolName));
    }
    for name in ["", "Bad", "1x", "has-dash"] {
        let e = reason(vec![root()], vec![FakeTool::ok(name)]).await;
        assert_eq!(e.reason(), Some(ConfigReason::InvalidToolName), "{name}");
    }

    let schemas = [
        serde_json::json!("string"),
        serde_json::json!({ "type": "array" }),
        serde_json::json!({ "type": "object", "properties": [] }),
        serde_json::json!({ "type": "object", "required": "q" }),
        serde_json::json!({ "type": "object", "properties": {}, "required": ["q"] }),
        serde_json::json!({ "type": "object", "properties": {"q": {}}, "required": [1] }),
    ];
    for s in schemas {
        let e = reason(vec![root()], vec![FakeTool::with_schema("t", s.clone())]).await;
        assert_eq!(e.reason(), Some(ConfigReason::InvalidToolSchema), "{s}");
    }
}

#[test]
fn build_inside_existing_runtime_does_not_nest_a_runtime() {
    // Build inside the host's current-thread runtime: a library that blocks on its own runtime
    // would panic here.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let o = build(vec![root()], vec![]).await.unwrap();
        o.shutdown().await.unwrap();
    });
}
