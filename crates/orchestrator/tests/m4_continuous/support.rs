//! Shared harness for the continuous-execution tests: scripted gateway, real SQLite.
pub use orchestrator::test_support::ScriptedGateway;
pub use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, GatewayError, HostTool, MessageRole,
    MessageView, ModelRequest, ModelResponse, ModelRole, ModelToolCall, Orchestrator,
    OrchestratorConfig, OrchestratorError, PageRequest, RunStatus, StreamEvent, ToolContext,
    ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
pub use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
pub use sqlx::{Connection, Row, SqliteConnection};
pub use std::path::PathBuf;
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::Duration;

pub const ROOT_MARK: &str = "You are the root test agent.";
pub const CHILD_MARK: &str = "You are the worker test agent.";
pub const OBJECTIVE: &str = "OBJECTIVE-7731: audit every module and report";

#[derive(Clone, Copy)]
pub enum Behavior {
    Echo,
    Big(usize),
    Sleep(Duration),
}

pub type Log = Arc<Mutex<Vec<String>>>;

pub struct Probe {
    name: &'static str,
    behavior: Behavior,
    runs: Arc<AtomicUsize>,
    log: Log,
}

impl Probe {
    pub fn new(name: &'static str, behavior: Behavior) -> (Arc<Self>, Arc<AtomicUsize>, Log) {
        let runs = Arc::new(AtomicUsize::new(0));
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Self {
            name,
            behavior,
            runs: runs.clone(),
            log: log.clone(),
        });
        (probe, runs, log)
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
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        let text = args["text"].as_str().unwrap_or_default().to_owned();
        self.log.lock().unwrap().push(format!("start:{text}"));
        let content = match self.behavior {
            Behavior::Echo => format!("{}:{text}", self.name),
            Behavior::Big(n) => format!("{text}:{}", "x".repeat(n)),
            Behavior::Sleep(d) => {
                tokio::time::sleep(d).await;
                format!("{}:slept", self.name)
            }
        };
        self.log.lock().unwrap().push(format!("end:{text}"));
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content,
            metadata: Value::Null,
        })
    }
}

/// Runtime config plus the agents to build with; derefs to the config so tests tweak `runtime`.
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

impl Setup {
    /// Per-step fast retries of every agent (the old config set it per provider).
    pub fn set_fast_retries(&mut self, n: u8) {
        for agent in &mut self.agents {
            agent.limits.fast_retries = n;
        }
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

    pub fn worker(&self, tools: &[&str]) -> AgentDefinition {
        AgentDefinition::new("worker", "fake", "model-x")
            .with_mode(AgentMode::Subagent)
            .with_description("Does long work")
            .with_instructions(CHILD_MARK)
            .with_allowed_tools(tools.iter().copied())
    }

    pub fn config(&self, agents: Vec<AgentDefinition>) -> Setup {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        Setup { cfg, agents }
    }

    /// Forces compaction early: threshold about 6 KB, keep the 2 most recent exchanges.
    pub fn small_context(&self, agents: Vec<AgentDefinition>) -> Setup {
        let mut cfg = self.config(agents);
        cfg.runtime.context_limit_tokens = 3_000;
        cfg.runtime.compaction_threshold_percent = 50;
        cfg.runtime.compaction_keep_recent = 2;
        cfg
    }

    pub async fn sql(&self) -> SqliteConnection {
        let opts = SqliteConnectOptions::new()
            .filename(self.store().join("orchestrator.db"))
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        SqliteConnection::connect_with(&opts).await.unwrap()
    }

    pub async fn scalar(&self, sql: &str) -> i64 {
        let mut c = self.sql().await;
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .fetch_one(&mut c)
            .await
            .unwrap()
            .get(0)
    }
}

pub fn alice() -> CallerContext {
    CallerContext::new("alice", "ws1")
}

pub async fn build(
    setup: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Orchestrator {
    build_with(setup, gw, tools).await.unwrap()
}

pub async fn build_with(
    setup: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Result<Orchestrator, OrchestratorError> {
    Orchestrator::builder(setup.cfg)
        .gateway(gw.clone())
        .agents(setup.agents)
        .host_tools(tools)
        .build()
        .await
}

/// Polls with a real-time guard (some tests run with a paused tokio clock).
pub async fn wait_terminal(o: &Orchestrator, s: &str, t: &str) -> AgentResult {
    let started = std::time::Instant::now();
    loop {
        let r = o.sessions().result(&alice(), s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "run stuck: {r:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub async fn run_turn(o: &Orchestrator, sid: &str, text: &str) -> AgentResult {
    let turn = o.sessions().submit(&alice(), sid, text).await.unwrap();
    wait_terminal(o, sid, &turn.turn_id).await
}

pub async fn history(o: &Orchestrator, sid: &str) -> Vec<MessageView> {
    let (sessions, caller) = (o.sessions(), alice());
    let page = sessions
        .history(&caller, sid, PageRequest::first(500))
        .await;
    page.unwrap().items
}

pub async fn root_session(
    env: &Env,
    cfg: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> (Orchestrator, String) {
    let _ = env;
    let o = build(cfg, gw, tools).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    (o, sid)
}

pub fn call(id: &str, tool: &str, text: &str) -> (String, String, Value) {
    (id.into(), tool.into(), json!({ "text": text }))
}

pub fn push_call(gw: &ScriptedGateway, id: &str, tool: &str, text: &str) {
    let (i, t, a) = call(id, tool, text);
    gw.push_tool_calls("", vec![(&i, &t, a)]);
}

/// Every Tool message pairs with the assistant call before it in the same request, and every
/// assistant call has all of its results (nothing dangling).
pub fn assert_pairs_complete(req: &ModelRequest) {
    let mut open: Vec<String> = Vec::new();
    for m in &req.messages {
        match m.role {
            ModelRole::Assistant => {
                assert!(open.is_empty(), "assistant before results of {open:?}");
                open = m.tool_calls.iter().map(|c| c.id.clone()).collect();
            }
            ModelRole::Tool => {
                let id = m.tool_call_id.clone().expect("tool result has call id");
                let pos = open
                    .iter()
                    .position(|o| *o == id)
                    .unwrap_or_else(|| panic!("orphan tool result {id}"));
                open.remove(pos);
            }
            ModelRole::User => assert!(open.is_empty(), "user inside open exchange {open:?}"),
        }
    }
}

/// A tool that declares its own timeout instead of the global `tool_timeout`.
pub struct WithTimeout(pub Arc<Probe>, pub Duration);

#[async_trait::async_trait]
impl HostTool for WithTimeout {
    fn descriptor(&self) -> ToolDescriptor {
        self.0.descriptor()
    }

    fn timeout(&self) -> Option<Duration> {
        Some(self.1)
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        self.0.execute(ctx, args).await
    }
}
