//! Shared harness for the parent-child tests: scripted gateway, real SQLite, a root and a reviewer agent.
pub use orchestrator::test_support::ScriptedGateway;
pub use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, ErrorCode, GatewayError, HostTool,
    MessageRole, MessageView, ModelRequest, ModelResponse, ModelRole, ModelToolCall, Orchestrator,
    OrchestratorConfig, OrchestratorError, PageRequest, RunStatus, SessionPolicy, ToolContext,
    ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
pub use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
pub use sqlx::{Connection, Row, SqliteConnection};
pub use std::path::PathBuf;
pub use std::sync::Arc;
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::time::Duration;

pub const ROOT_MARK: &str = "You are the root test agent.";
pub const REVIEWER_MARK: &str = "You are the reviewer test agent.";
pub const PLACEHOLDER: &str = "Subagent completed without a text response.";

#[derive(Clone, Copy)]
pub enum Behavior {
    Echo,
    Sleep(Duration),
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
        let content = match self.behavior {
            Behavior::Echo => format!("{}:{text}", self.name),
            Behavior::Sleep(d) => {
                tokio::time::sleep(d).await;
                format!("{}:slept", self.name)
            }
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

    pub fn skills(&self) -> PathBuf {
        self.dir.path().join("skills")
    }

    pub fn add_skill(&self, id: &str, body: &str) {
        let d = self.skills().join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: desc of {id}\n---\n{body}\n"),
        )
        .unwrap();
    }

    /// Root: provider `fake` / `model-x`, mode Primary.
    pub fn root(&self, tools: &[&str], skills: &[&str]) -> AgentDefinition {
        AgentDefinition::new("root", "fake", "model-x")
            .with_mode(AgentMode::Primary)
            .with_instructions(ROOT_MARK)
            .with_allowed_tools(tools.iter().copied())
            .with_allowed_skills(skills.iter().copied())
    }

    /// Child: a different model (`model-y`), mode Subagent.
    pub fn reviewer(&self, tools: &[&str], skills: &[&str]) -> AgentDefinition {
        AgentDefinition::new("reviewer", "fake", "model-y")
            .with_mode(AgentMode::Subagent)
            .with_description("Reviews code and reports findings")
            .with_instructions(REVIEWER_MARK)
            .with_allowed_tools(tools.iter().copied())
            .with_allowed_skills(skills.iter().copied())
    }

    pub fn config(&self, agents: Vec<AgentDefinition>) -> Setup {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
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

pub async fn build(
    setup: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Orchestrator {
    build_with(setup, gw, tools).await.unwrap()
}

pub async fn wait_terminal(o: &Orchestrator, who: &CallerContext, s: &str, t: &str) -> AgentResult {
    let started = std::time::Instant::now();
    loop {
        let r = o.sessions().result(who, s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "run stuck: {r:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn wait_until(mut cond: impl FnMut() -> bool) {
    let started = std::time::Instant::now();
    while !cond() {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "condition not met"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn run_turn(o: &Orchestrator, sid: &str, text: &str) -> AgentResult {
    let turn = o.sessions().submit(&alice(), sid, text).await.unwrap();
    wait_terminal(o, &alice(), sid, &turn.turn_id).await
}

pub async fn history(o: &Orchestrator, sid: &str) -> Vec<MessageView> {
    let (sessions, caller) = (o.sessions(), alice());
    let page = sessions
        .history(&caller, sid, PageRequest::first(200))
        .await;
    page.unwrap().items
}

pub fn tool_texts(h: &[MessageView]) -> Vec<String> {
    h.iter()
        .filter(|m| m.role == MessageRole::Tool)
        .map(|m| m.text.clone())
        .collect()
}

pub fn sub_new(agent: &str, prompt: &str) -> Value {
    json!({ "agent": agent, "description": "task", "prompt": prompt })
}

pub fn sub_resume(agent: &str, session_id: &str, prompt: &str) -> Value {
    json!({ "agent": agent, "description": "task", "prompt": prompt, "session_id": session_id })
}

/// `sessionID="..."` of the latest `subagent` tool result in the request.
pub fn session_id_in(req: &ModelRequest) -> String {
    let text = req
        .messages
        .iter()
        .rev()
        .find(|m| m.role == ModelRole::Tool)
        .map(|m| m.text.clone())
        .expect("a tool result in the request");
    let rest = text
        .split("sessionID=\"")
        .nth(1)
        .unwrap_or_else(|| panic!("no sessionID in: {text}"));
    rest.split('"').next().unwrap().to_owned()
}

pub fn tool_call_response(id: &str, args: Value) -> ModelResponse {
    ModelResponse {
        text: String::new(),
        finish_reason: "tool_use".into(),
        tool_calls: vec![ModelToolCall {
            id: id.into(),
            name: "subagent".into(),
            arguments: args,
            signature: None,
        }],
        usage: None,
    }
}

pub fn is_child_request(r: &ModelRequest) -> bool {
    r.system.contains(REVIEWER_MARK) && !ScriptedGateway::is_summary_request(r)
}

pub struct Link {
    pub child_session_id: Option<String>,
    pub child_turn_id: Option<String>,
    pub status: String,
}

pub async fn links(env: &Env, session_id: &str) -> Vec<Link> {
    let mut c = env.sql().await;
    sqlx::query(
        "SELECT child_session_id, child_turn_id, status FROM tool_invocations \
         WHERE session_id = ?1 AND tool_name = 'subagent' ORDER BY rowid",
    )
    .bind(session_id)
    .fetch_all(&mut c)
    .await
    .unwrap()
    .iter()
    .map(|r| Link {
        child_session_id: r.get(0),
        child_turn_id: r.get(1),
        status: r.get(2),
    })
    .collect()
}

pub async fn scalar_i64(env: &Env, sql: &str, bind: &str) -> i64 {
    let mut c = env.sql().await;
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bind)
        .fetch_one(&mut c)
        .await
        .unwrap()
        .get(0)
}

pub async fn root_with_reviewer(
    env: &Env,
    gw: &Arc<ScriptedGateway>,
    root_tools: &[&str],
    reviewer_tools: &[&str],
    tools: Vec<Arc<dyn HostTool>>,
) -> (Orchestrator, String) {
    let cfg = env.config(vec![
        env.root(root_tools, &[]),
        env.reviewer(reviewer_tools, &[]),
    ]);
    let o = build(cfg, gw, tools).await;
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    (o, sid)
}
