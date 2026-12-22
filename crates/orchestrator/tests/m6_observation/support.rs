//! Harness shared by the observation tests: scripted gateway, real SQLite, a root and a reviewer.
#![allow(dead_code)]
pub use orchestrator::test_support::{FeedFault, ScriptedGateway};
pub use orchestrator::{
    AgentDefinition, AgentMode, CallerContext, ConfigReason, ErrorCode, ExecutionEvent,
    FamilySnapshot, FeedItem, GatewayError, HostTool, InvocationStatus, MessageRole, ModelResponse,
    ModelToolCall, Orchestrator, OrchestratorConfig, PageRequest, RunStatus, StreamEvent,
    Subscription, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
pub use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
pub use sqlx::{Connection, SqliteConnection};
pub use std::collections::HashMap;
pub use std::path::PathBuf;
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::Duration;

pub const ROOT_MARK: &str = "You are the root test agent.";
pub const REVIEWER_MARK: &str = "You are the reviewer test agent.";

#[derive(Clone)]
pub enum Behavior {
    Echo,
    /// `n` progress updates, `gap` apart.
    Progress {
        n: usize,
        gap: Duration,
    },
    /// `n` back-to-back progress updates (throttle check).
    Burst(usize),
    /// Progress that mentions a credential.
    LeakProgress,
    /// Progress with a percentage, including one above 100.
    Percent,
    Sleep(Duration),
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

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        match &self.behavior {
            Behavior::Echo => {}
            Behavior::Progress { n, gap } => {
                for i in 0..*n {
                    ctx.progress(&format!("step {i}"));
                    tokio::time::sleep(*gap).await;
                }
            }
            Behavior::Burst(n) => {
                for i in 0..*n {
                    ctx.progress(&format!("tick {i}"));
                }
            }
            Behavior::Percent => {
                ctx.progress("half");
                tokio::time::sleep(Duration::from_millis(30)).await;
                ctx.progress_with_percent("done soon", 250);
            }
            Behavior::LeakProgress => ctx.progress("auth header sk-test-not-real sent"),
            Behavior::Sleep(d) => tokio::time::sleep(*d).await,
        }
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("{}:done", self.name),
            metadata: Value::Null,
        })
    }
}

/// Runtime config plus the agents to build with; derefs to the config so tests tweak `runtime`.
#[derive(Clone)]
pub struct Setup {
    pub cfg: OrchestratorConfig,
    pub agents: Vec<AgentDefinition>,
}

impl std::ops::Deref for Setup {
    type Target = OrchestratorConfig;
    fn deref(&self) -> &OrchestratorConfig {
        &self.cfg
    }
}

impl std::ops::DerefMut for Setup {
    fn deref_mut(&mut self) -> &mut OrchestratorConfig {
        &mut self.cfg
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

    pub fn root(&self, tools: &[&str]) -> AgentDefinition {
        AgentDefinition::new("root", "fake", "model-x")
            .with_mode(AgentMode::Primary)
            .with_instructions(ROOT_MARK)
            .with_allowed_tools(tools.iter().copied())
    }

    pub fn reviewer(&self) -> AgentDefinition {
        AgentDefinition::new("reviewer", "fake", "model-x")
            .with_mode(AgentMode::Subagent)
            .with_description("Reviews code and reports findings")
            .with_instructions(REVIEWER_MARK)
    }

    pub fn config(&self, agents: Vec<AgentDefinition>) -> Setup {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        cfg.runtime.progress_min_interval = Duration::from_millis(10);
        Setup { cfg, agents }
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
    setup: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
    fault: Option<Arc<FeedFault>>,
) -> Arc<Orchestrator> {
    let mut b = Orchestrator::builder(setup.cfg)
        .gateway(gw.clone())
        .agents(setup.agents)
        .host_tools(tools);
    if let Some(f) = fault {
        b = b.feed_fault(f);
    }
    Arc::new(b.build().await.unwrap())
}

/// A single root agent, with the `probe` tool when given.
pub async fn single(
    env: &Env,
    gw: &Arc<ScriptedGateway>,
    tool: Option<Arc<dyn HostTool>>,
) -> (Arc<Orchestrator>, String) {
    let names: &[&str] = if tool.is_some() { &["probe"] } else { &[] };
    let o = build(
        env.config(vec![env.root(names)]),
        gw,
        tool.into_iter().collect(),
        None,
    )
    .await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    (o, sid)
}

pub async fn family(
    env: &Env,
    gw: &Arc<ScriptedGateway>,
    fault: Option<Arc<FeedFault>>,
) -> (Arc<Orchestrator>, String) {
    let o = build(
        env.config(vec![env.root(&["subagent"]), env.reviewer()]),
        gw,
        vec![],
        fault,
    )
    .await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    (o, sid)
}

pub async fn wait_terminal(o: &Orchestrator, session: &str, turn: &str) -> RunStatus {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let r = o.sessions().result(&alice(), session, turn).await.unwrap();
        if r.status != RunStatus::Running {
            return r.status;
        }
        assert!(tokio::time::Instant::now() < deadline, "run stuck: {r:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn run_turn(o: &Orchestrator, sid: &str, text: &str) -> RunStatus {
    let turn = o.sessions().submit(&alice(), sid, text).await.unwrap();
    wait_terminal(o, sid, &turn.turn_id).await
}

pub fn call(id: &str, name: &str, args: Value) -> ModelResponse {
    ModelResponse {
        text: String::new(),
        finish_reason: "tool_use".into(),
        tool_calls: vec![ModelToolCall {
            id: id.into(),
            name: name.into(),
            arguments: args,
            signature: None,
        }],
        usage: None,
    }
}

pub fn probe_args() -> Value {
    json!({ "text": "x" })
}

pub fn child_family_script(gw: &Arc<ScriptedGateway>) {
    gw.push_response(call(
        "c1",
        "subagent",
        json!({ "agent": "reviewer", "description": "d", "prompt": "review" }),
    ));
    gw.push_delayed(
        Duration::from_millis(100),
        ModelResponse {
            text: "child verdict".into(),
            finish_reason: "end_turn".into(),
            tool_calls: vec![],
            usage: None,
        },
    );
    gw.push_text("root done");
}
