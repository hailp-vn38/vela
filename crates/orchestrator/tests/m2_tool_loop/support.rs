use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, HostTool, MessageRole, MessageView,
    ModelRequest, ModelRole, Orchestrator, OrchestratorConfig, PageRequest, RunStatus, ToolContext,
    ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum Behavior {
    Echo,
    Sleep(Duration),
    Panic,
    UntilCancelled,
}

pub struct Probe {
    name: &'static str,
    effect: ToolEffect,
    behavior: Behavior,
    runs: Arc<AtomicUsize>,
}

impl Probe {
    pub fn new(
        name: &'static str,
        effect: ToolEffect,
        behavior: Behavior,
    ) -> (Arc<Self>, Arc<AtomicUsize>) {
        let runs = Arc::new(AtomicUsize::new(0));
        let probe = Arc::new(Self {
            name,
            effect,
            behavior,
            runs: runs.clone(),
        });
        (probe, runs)
    }
}

#[async_trait::async_trait]
impl HostTool for Probe {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: self.name.into(),
            description: format!("probe {}", self.name),
            input_schema: json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
                "additionalProperties": false
            }),
            effect: self.effect,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        let text = args["text"].as_str().unwrap_or_default().to_owned();
        ctx.progress("working");
        let content = match self.behavior {
            Behavior::Echo => format!("{}:{text}", self.name),
            Behavior::Sleep(d) => {
                tokio::time::sleep(d).await;
                "late".into()
            }
            Behavior::Panic => panic!("boom"),
            Behavior::UntilCancelled => {
                while !ctx.is_cancelled() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                "stopped".into()
            }
        };
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content,
            metadata: Value::Null,
        })
    }
}

/// Tool whose descriptor changes while the orchestrator runs.
pub struct DynamicSchemaTool {
    pub state: Arc<Mutex<(String, Vec<String>)>>,
}

#[async_trait::async_trait]
impl HostTool for DynamicSchemaTool {
    fn descriptor(&self) -> ToolDescriptor {
        let (description, modes) = self.state.lock().unwrap().clone();
        ToolDescriptor {
            name: "dynamic_video".into(),
            description,
            input_schema: json!({
                "type": "object",
                "properties": { "mode": { "type": "string", "enum": modes } },
                "required": ["mode"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("ran mode={}", args["mode"].as_str().unwrap_or_default()),
            metadata: json!({}),
        })
    }
}

pub struct Env {
    pub dir: tempfile::TempDir,
}

impl Env {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    pub fn store(&self) -> PathBuf {
        self.dir.path().join("store")
    }

    pub fn skills(&self) -> PathBuf {
        self.dir.path().join("skills")
    }

    pub fn config(&self) -> OrchestratorConfig {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        cfg
    }

    pub fn agent(&self, tools: &[&str], skills: &[&str]) -> AgentDefinition {
        AgentDefinition::new("root", "fake", "model-x")
            .with_mode(AgentMode::Primary)
            .with_instructions("You are the root test agent.")
            .with_allowed_tools(tools.iter().copied())
            .with_allowed_skills(skills.iter().copied())
    }

    pub async fn sql(&self) -> SqliteConnection {
        let opts = SqliteConnectOptions::new()
            .filename(self.store().join("orchestrator.db"))
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        SqliteConnection::connect_with(&opts).await.unwrap()
    }
}

pub fn alice() -> CallerContext {
    CallerContext::new("alice", "ws1")
}

pub async fn build(
    cfg: OrchestratorConfig,
    agent: AgentDefinition,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Orchestrator {
    Orchestrator::builder(cfg)
        .gateway(gw.clone())
        .agents(vec![agent])
        .host_tools(tools)
        .build()
        .await
        .unwrap()
}

pub async fn wait_terminal(o: &Orchestrator, s: &str, t: &str) -> AgentResult {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let r = o.sessions().result(&alice(), s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(tokio::time::Instant::now() < deadline, "run stuck: {r:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn run_turn(o: &Orchestrator, sid: &str, text: &str) -> AgentResult {
    let turn = o.sessions().submit(&alice(), sid, text).await.unwrap();
    wait_terminal(o, sid, &turn.turn_id).await
}

pub async fn history(o: &Orchestrator, sid: &str) -> Vec<MessageView> {
    let (sessions, caller) = (o.sessions(), alice());
    let page = sessions
        .history(&caller, sid, PageRequest::first(200))
        .await;
    page.unwrap().items
}

pub fn tool_messages(h: &[MessageView]) -> Vec<&MessageView> {
    h.iter().filter(|m| m.role == MessageRole::Tool).collect()
}

pub fn tool_texts(req: &ModelRequest) -> Vec<String> {
    let tools = req.messages.iter().filter(|m| m.role == ModelRole::Tool);
    tools.map(|m| m.text.clone()).collect()
}

pub async fn one_session(
    env: &Env,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
    agent: AgentDefinition,
) -> (Orchestrator, String) {
    let o = build(env.config(), agent, gw, tools).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    (o, sid)
}
