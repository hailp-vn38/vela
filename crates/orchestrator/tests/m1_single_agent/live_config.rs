//! Archive and live reconfiguration (ported from the old crate's `m1_single_agent`).
use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, ErrorCode, GatewayError, HostTool, ModelGateway, ModelProvider,
    ModelRequest, ModelResponse, Orchestrator, OrchestratorConfig, RunStatus, StreamSink,
    ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// A scripted gateway whose provider list the test can change after `build`.
pub struct SwitchGateway {
    pub inner: Arc<ScriptedGateway>,
    ids: Mutex<Vec<String>>,
}

impl SwitchGateway {
    pub fn new(inner: &Arc<ScriptedGateway>, ids: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            inner: inner.clone(),
            ids: Mutex::new(ids.iter().map(|s| (*s).to_owned()).collect()),
        })
    }

    pub fn set_providers(&self, ids: &[&str]) {
        *self.ids.lock().unwrap() = ids.iter().map(|s| (*s).to_owned()).collect();
    }
}

#[async_trait::async_trait]
impl ModelGateway for SwitchGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        let ids = self.ids.lock().unwrap();
        ids.iter()
            .map(|id| ModelProvider::new(id.clone(), format!("fp-{id}")))
            .collect()
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.inner.complete(request, cancel, sink).await
    }
}

struct PingTool;

#[async_trait::async_trait]
impl HostTool for PingTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "ping".into(),
            description: "ping tool".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(
        &self,
        ctx: ToolContext,
        _args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: "pong".into(),
            metadata: serde_json::Value::Null,
        })
    }
}

fn root_agent(provider: &str, model: &str, prompt: &str) -> AgentDefinition {
    AgentDefinition::new("root", provider, model)
        .with_mode(AgentMode::Primary)
        .with_instructions(prompt)
}

async fn build_switch(
    env: &Env,
    gw: &Arc<SwitchGateway>,
    agents: Vec<AgentDefinition>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Orchestrator {
    let cfg: OrchestratorConfig = env.config();
    Orchestrator::builder(cfg)
        .gateway(gw.clone())
        .agents(agents)
        .host_tools(tools)
        .build()
        .await
        .unwrap()
}

#[tokio::test]
async fn at18_archived_session_rejects_submit_but_history_stays_readable() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "hi").await.unwrap();
    wait_terminal(&o, &sid, &t.turn_id).await;

    o.sessions().archive(&alice(), &sid).await.unwrap();
    o.sessions().archive(&alice(), &sid).await.unwrap(); // idempotent
    let err = o
        .sessions()
        .submit(&alice(), &sid, "again")
        .await
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::SessionArchived);
    assert_eq!(err.code().as_str(), "SESSION_ARCHIVED");

    assert_eq!(history_texts(&o, &sid).await.len(), 2);
    assert_eq!(
        gw.call_count(),
        1,
        "rejected submit must not reach the model"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn live_reconfigure_updates_provider_model_steps_and_prompt() {
    let env = Env::new();
    let scripted = ScriptedGateway::new();
    scripted.push_tool_calls("", vec![("call-1", "ping", serde_json::json!({}))]);
    scripted.push_text("reply-1");
    scripted.push_text("reply-2");
    let gw = SwitchGateway::new(&scripted, &["fake", "fake-v2"]);
    let first = root_agent("fake", "model-x", AGENT_PROMPT).with_allowed_tools(["ping"]);
    let o = build_switch(
        &env,
        &gw,
        vec![first, Env::agents().remove(1)],
        vec![Arc::new(PingTool)],
    )
    .await;
    assert_eq!(o.agents().ids(), vec!["root", "sub"]);

    // Hold the gateway on step 1 of turn 1 to reconfigure while it is in flight.
    scripted.hold();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t1 = o.sessions().submit(&alice(), &sid, "hello").await.unwrap();
    wait_until(|| scripted.call_count() >= 1).await;

    o.agents()
        .reconfigure(vec![
            root_agent("fake-v2", "model-v2", "Updated custom root system prompt.")
                .with_allowed_tools(["ping"])
                .with_steps(4)
                .with_max_output_tokens(2048),
            AgentDefinition::new("sub", "fake-v2", "model-sub-v2")
                .with_mode(AgentMode::Subagent)
                .with_description("Updated subagent description"),
        ])
        .await
        .unwrap();

    scripted.release();
    let r1 = wait_terminal(&o, &sid, &t1.turn_id).await;
    assert_eq!(r1.status, RunStatus::Completed);
    assert_eq!(r1.output.as_deref(), Some("reply-1"));

    let after = o.agents().definitions();
    let root = after.iter().find(|d| d.id == "root").unwrap();
    assert_eq!(root.provider_id, "fake-v2");
    assert_eq!(root.model_id, "model-v2");
    assert_eq!(root.steps, Some(4));
    assert_eq!(root.llm.max_output_tokens, Some(2048));

    let t2 = o
        .sessions()
        .submit(&alice(), &sid, "after reconfigure")
        .await
        .unwrap();
    let r2 = wait_terminal(&o, &sid, &t2.turn_id).await;
    assert_eq!(r2.status, RunStatus::Completed);
    assert_eq!(r2.output.as_deref(), Some("reply-2"));

    let requests = scripted.requests();
    assert_eq!(requests.len(), 3);
    // Both steps of the in-flight turn keep the definition it started with.
    for req in &requests[0..2] {
        assert_eq!(req.provider_id, "fake");
        assert_eq!(req.model_id, "model-x");
        assert!(req.system.contains(AGENT_PROMPT));
        assert!(!req.system.contains("Updated custom root system prompt."));
    }
    assert_eq!(requests[2].provider_id, "fake-v2");
    assert_eq!(requests[2].model_id, "model-v2");
    assert_eq!(requests[2].params.max_output_tokens, Some(2048));
    assert!(
        requests[2]
            .system
            .contains("Updated custom root system prompt.")
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn reconfigure_picks_up_new_gateway_provider() {
    let env = Env::new();
    let scripted = ScriptedGateway::new();
    scripted.push_text("from the new provider");
    let gw = SwitchGateway::new(&scripted, &["fake"]);
    let o = build_switch(
        &env,
        &gw,
        vec![root_agent("fake", "model-x", AGENT_PROMPT)],
        vec![],
    )
    .await;

    // A provider the gateway does not report yet is rejected, and nothing changes.
    let moved = vec![root_agent("fresh", "model-new", AGENT_PROMPT)];
    let err = o.agents().reconfigure(moved.clone()).await.unwrap_err();
    assert_eq!(
        err.reason(),
        Some(orchestrator::ConfigReason::UnknownProvider)
    );
    assert_eq!(o.agents().definitions()[0].provider_id, "fake");

    gw.set_providers(&["fake", "fresh"]);
    o.agents().reconfigure(moved).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let t = o.sessions().submit(&alice(), &sid, "go").await.unwrap();
    let result = wait_terminal(&o, &sid, &t.turn_id).await;
    assert_eq!(result.status, RunStatus::Completed);
    assert_eq!(result.output.as_deref(), Some("from the new provider"));
    let request = scripted.requests().pop().unwrap();
    assert_eq!(
        (request.provider_id.as_str(), request.model_id.as_str()),
        ("fresh", "model-new")
    );
    o.shutdown().await.unwrap();
}
