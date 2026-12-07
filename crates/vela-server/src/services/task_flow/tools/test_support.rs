use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, CallerContext, HostTool, ModelRole, Orchestrator, OrchestratorConfig,
    RunStatus,
};
use serde_json::Value;

pub(super) struct ToolHarness {
    orchestrator: Orchestrator,
    gateway: Arc<ScriptedGateway>,
    caller: CallerContext,
    session: String,
}

impl ToolHarness {
    pub(super) async fn open(store: &Path, agent_id: &str, tools: Vec<Arc<dyn HostTool>>) -> Self {
        let gateway = ScriptedGateway::new();
        let agent = AgentDefinition::new(agent_id, "fake", "scripted")
            .with_instructions("tool acceptance test")
            .with_allowed_tools(tools.iter().map(|tool| tool.descriptor().name));
        let orchestrator = Orchestrator::builder(OrchestratorConfig::new(store))
            .gateway(gateway.clone())
            .agents(vec![agent])
            .host_tools(tools)
            .build()
            .await
            .unwrap();
        let caller = CallerContext::new("agent-owner", "agent-workspace");
        let session = orchestrator
            .sessions()
            .create(&caller, agent_id)
            .await
            .unwrap();
        Self {
            orchestrator,
            gateway,
            caller,
            session,
        }
    }

    pub(super) async fn call(&self, name: &str, args: Value) -> String {
        let call_id = format!("call-{}", self.gateway.requests().len());
        self.gateway
            .push_tool_calls("", vec![(&call_id, name, args)]);
        self.gateway.push_text("done");
        let sessions = self.orchestrator.sessions();
        let turn = sessions
            .submit(&self.caller, &self.session, "Run the requested tool")
            .await
            .unwrap();
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let result = sessions
                    .result(&self.caller, &self.session, &turn.turn_id)
                    .await
                    .unwrap();
                if result.status.is_terminal() {
                    return result;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(result.status, RunStatus::Completed, "{result:?}");
        self.gateway
            .requests()
            .last()
            .unwrap()
            .messages
            .iter()
            .find(|message| {
                message.role == ModelRole::Tool && message.tool_call_id.as_deref() == Some(&call_id)
            })
            .expect("the scripted model saw a tool result")
            .text
            .clone()
    }

    pub(super) async fn close(self) {
        self.orchestrator.shutdown().await.unwrap();
    }
}
