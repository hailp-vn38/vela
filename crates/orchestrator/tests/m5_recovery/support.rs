//! Shared harness for the recovery tests: scripted gateway, real SQLite, and a `Seed` that writes
//! a half-finished run straight into the database (a "dead process") while no orchestrator owns it.
pub use orchestrator::test_support::ScriptedGateway;
pub use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, ErrorCode, GatewayError, HostTool,
    MessageRole, MessageView, ModelRequest, ModelResponse, ModelRole, OperatorContext, Orchestrator,
    OrchestratorConfig, OrchestratorError, PageRequest, RunStatus, ToolContext, ToolDescriptor,
    ToolEffect, ToolError, ToolOutcome, VerifiedToolResolution,
};
pub use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
pub use sqlx::{Connection, Row, SqliteConnection};
pub use std::path::{Path, PathBuf};
pub use std::sync::atomic::{AtomicUsize, Ordering};
pub use std::sync::Arc;
pub use std::time::Duration;

pub const ROOT_MARK: &str = "You are the root test agent.";
pub const REVIEWER_MARK: &str = "You are the reviewer test agent.";
pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:9/v1";

/// Fingerprint the scripted gateway reports for an endpoint (the key is not part of it).
pub fn fingerprint_of(endpoint: &str) -> String {
    format!("fp:{endpoint}")
}


#[derive(Clone, Copy)]
pub enum Behavior {
    Echo,
    /// Dừng khi `ctx.is_cancelled()`.
    UntilCancelled,
    /// Bỏ qua cancel: ngủ đủ lâu (non-cooperative).
    Ignore(Duration),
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
        (
            Arc::new(Self {
                name,
                effect,
                behavior,
                runs: runs.clone(),
            }),
            runs,
        )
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
            Behavior::UntilCancelled => {
                while !ctx.is_cancelled() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                "stopped".into()
            }
            Behavior::Ignore(d) => {
                tokio::time::sleep(d).await;
                "finished-late".into()
            }
        };
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content,
            metadata: Value::Null,
        })
    }
}


/// Runtime config plus the agents and provider fingerprint to build with; derefs to the config.
pub struct Setup {
    pub cfg: OrchestratorConfig,
    pub agents: Vec<AgentDefinition>,
    pub fingerprint: String,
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
        Self { dir: tempfile::tempdir().unwrap() }
    }

    pub fn store(&self) -> PathBuf {
        self.dir.path().join("store")
    }

    pub fn root(&self, model: &str, tools: &[&str]) -> AgentDefinition {
        AgentDefinition::new("root", "fake", model)
            .with_mode(AgentMode::Primary)
            .with_instructions(ROOT_MARK)
            .with_allowed_tools(tools.iter().copied())
    }

    pub fn reviewer(&self, tools: &[&str]) -> AgentDefinition {
        AgentDefinition::new("reviewer", "fake", "model-y")
            .with_mode(AgentMode::Subagent)
            .with_description("Reviews code and reports findings")
            .with_instructions(REVIEWER_MARK)
            .with_allowed_tools(tools.iter().copied())
    }

    /// `endpoint` decides the provider fingerprint; the key is accepted for symmetry and ignored.
    pub fn config_with(&self, agents: Vec<AgentDefinition>, endpoint: &str, _key: &str) -> Setup {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        Setup { cfg, agents, fingerprint: fingerprint_of(endpoint) }
    }

    pub fn config(&self, agents: Vec<AgentDefinition>) -> Setup {
        self.config_with(agents, DEFAULT_ENDPOINT, "sk-test-not-real")
    }

    pub fn agents(&self, tools: &[&str]) -> Vec<AgentDefinition> {
        vec![self.root("model-x", tools), self.reviewer(&[])]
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

pub fn operator() -> OperatorContext {
    OperatorContext::new("op-1", "alice", "ws1").with_resolve_capability()
}

pub async fn build(
    setup: Setup,
    gw: &Arc<ScriptedGateway>,
    tools: Vec<Arc<dyn HostTool>>,
) -> Result<Orchestrator, OrchestratorError> {
    gw.set_fingerprint(&setup.fingerprint);
    Orchestrator::builder(setup.cfg)
        .gateway(gw.clone())
        .agents(setup.agents)
        .host_tools(tools)
        .build()
        .await
}

pub async fn wait_terminal(o: &Orchestrator, s: &str, t: &str) -> AgentResult {
    let started = std::time::Instant::now();
    loop {
        let r = o.sessions().result(&alice(), s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(started.elapsed() < Duration::from_secs(15), "run stuck: {r:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn wait_until(mut cond: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while !cond() {
        assert!(tokio::time::Instant::now() < deadline, "condition not met");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn history(o: &Orchestrator, s: &str) -> Vec<MessageView> {
    let (sessions, caller) = (o.sessions(), alice());
    let page = sessions.history(&caller, s, PageRequest::first(200)).await;
    page.unwrap().items
}

pub fn tool_texts(h: &[MessageView]) -> Vec<String> {
    h.iter().filter(|m| m.role == MessageRole::Tool).map(|m| m.text.clone()).collect()
}

/// Valid arguments for the seeded tool.
pub fn args_of(tool: &str) -> Value {
    if tool == "subagent" {
        sub_new("seeded delegation")
    } else {
        json!({ "text": "x" })
    }
}

/// Creates a session, closes the engine (the store is free) and returns the session id with the
/// fingerprint of the default endpoint, ready to be seeded as a "dead" process.
pub async fn fresh_session(
    env: &Env,
    tools: Vec<Arc<dyn HostTool>>,
    names: &[&str],
) -> (String, String) {
    let gw = ScriptedGateway::new();
    let o = build(env.config(env.agents(names)), &gw, tools).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    o.shutdown().await.unwrap();
    (sid, fingerprint_of(DEFAULT_ENDPOINT))
}


/// Dựng dở dang trực tiếp trong SQLite (process "đã chết"): chỉ dùng khi không có
/// Orchestrator nào đang giữ store.
pub struct Seed<'a> {
    pub conn: &'a mut SqliteConnection,
    pub sid: String,
    pub seq: i64,
    pub agent: (&'static str, &'static str),
}

impl<'a> Seed<'a> {
    pub fn new(conn: &'a mut SqliteConnection, sid: &str) -> Self {
        Self {
            conn,
            sid: sid.into(),
            seq: 1,
            agent: ("root", "model-x"),
        }
    }

    /// Run của session này thuộc agent `reviewer` (child).
    pub fn for_reviewer(mut self) -> Self {
        self.agent = ("reviewer", "model-y");
        self
    }

    pub async fn user(&mut self, text: &str) {
        self.message(None, "user", json!({ "text": text }), None, None)
            .await;
    }

    pub async fn message(
        &mut self,
        run: Option<&str>,
        role: &str,
        content: Value,
        call_id: Option<&str>,
        invocation: Option<&str>,
    ) -> String {
        let id = format!("{}-msg-{}", self.sid, self.seq);
        sqlx::query(
            "INSERT INTO messages(id, session_id, sequence, role, content_json, tool_call_id, \
             tool_invocation_id, run_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(&id)
        .bind(&self.sid)
        .bind(self.seq)
        .bind(role)
        .bind(content.to_string())
        .bind(call_id)
        .bind(invocation)
        .bind(run)
        .execute(&mut *self.conn)
        .await
        .unwrap();
        self.seq += 1;
        id
    }

    pub async fn run(
        &mut self,
        id: &str,
        turn: &str,
        attempt: i64,
        fingerprint: &str,
        status: &str,
        code: Option<&str>,
    ) {
        sqlx::query(
            "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
             provider_id, model_id, provider_config_fingerprint, status, error_code) \
             VALUES(?1, ?2, ?3, ?4, ?5, 'fake', ?6, ?7, ?8, ?9)",
        )
        .bind(id)
        .bind(&self.sid)
        .bind(self.agent.0)
        .bind(turn)
        .bind(attempt)
        .bind(self.agent.1)
        .bind(fingerprint)
        .bind(status)
        .bind(code)
        .execute(&mut *self.conn)
        .await
        .unwrap();
    }

    /// Assistant message với tool calls `(provider call id, tool, text arg)`.
    pub async fn assistant_calls(&mut self, run: &str, calls: &[(&str, &str)]) -> String {
        let tool_calls: Vec<Value> = calls
            .iter()
            .map(|(id, tool)| json!({ "id": id, "name": tool, "arguments": args_of(tool) }))
            .collect();
        self.message(
            Some(run),
            "assistant",
            json!({ "text": "", "tool_calls": tool_calls }),
            None,
            None,
        )
        .await
    }

    /// `(invocation id, provider call id, tool, status)`.
    pub async fn invocation(
        &mut self,
        run: &str,
        assistant_msg: &str,
        inv: &str,
        call_id: &str,
        tool: &str,
        status: &str,
    ) {
        sqlx::query(
            "INSERT INTO tool_invocations(id, session_id, run_id, tool_call_id, \
             assistant_message_id, tool_name, arguments_json, status) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?8, ?7)",
        )
        .bind(inv)
        .bind(&self.sid)
        .bind(run)
        .bind(call_id)
        .bind(assistant_msg)
        .bind(tool)
        .bind(status)
        .bind(args_of(tool).to_string())
        .execute(&mut *self.conn)
        .await
        .unwrap();
    }

    pub async fn settle(&mut self, run: &str, inv: &str, call_id: &str, text: &str) {
        sqlx::query(
            "UPDATE tool_invocations SET status = 'completed', \
             result_json = '{\"content\":\"done\"}' WHERE id = ?1",
        )
        .bind(inv)
        .execute(&mut *self.conn)
        .await
        .unwrap();
        self.message(
            Some(run),
            "tool",
            json!({ "text": text, "is_error": false }),
            Some(call_id),
            Some(inv),
        )
        .await;
    }

    pub async fn finish(self) {
        sqlx::query("UPDATE sessions SET next_sequence = ?2 WHERE id = ?1")
            .bind(&self.sid)
            .bind(self.seq)
            .execute(&mut *self.conn)
            .await
            .unwrap();
    }
}

pub async fn one(conn: &mut SqliteConnection, sql: &str, bind: &str) -> String {
    sqlx::query(sql)
        .bind(bind)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
        .get::<String, _>(0)
}

pub async fn count(conn: &mut SqliteConnection, sql: &str, bind: &str) -> i64 {
    sqlx::query(sql)
        .bind(bind)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
        .get(0)
}
pub fn has_pair(req: &ModelRequest, call_id: &str, text: &str) -> bool {
    req.messages.iter().any(|m| {
        m.role == ModelRole::Tool
            && m.tool_call_id.as_deref() == Some(call_id)
            && m.text.contains(text)
    })
}

pub fn sub_new(prompt: &str) -> Value {
    json!({ "agent": "reviewer", "description": "task", "prompt": prompt })
}
