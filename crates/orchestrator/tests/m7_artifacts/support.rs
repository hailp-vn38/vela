//! Harness shared by the artifact tests: scripted gateway, real SQLite, local artifact store.
#![allow(dead_code, unused_imports)]
pub use orchestrator::test_support::{ArtifactFault, ScriptedGateway};
pub use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, ArtifactInput, ArtifactRole, CallerContext, ErrorCode,
    FeedItem, GatewayError, HostTool, MessageRole, ModelRequest, ModelResponse, ModelRole,
    ModelToolCall, OperatorContext, Orchestrator, OrchestratorBuilder, OrchestratorConfig,
    PageRequest, RunStatus, StreamEvent, ToolContext, ToolDescriptor, ToolEffect, ToolError,
    ToolOutcome, VerifiedToolResolution,
};
pub use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
pub use sqlx::{Connection, Row, SqliteConnection};
pub use std::collections::HashMap;
pub use std::path::PathBuf;
pub use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::Duration;
pub use tokio::io::AsyncReadExt;

pub const ROOT_MARK: &str = "You are the root coordinator agent.";
pub const WORKER_MARK: &str = "You are the worker subagent.";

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

impl Setup {
    /// A builder holding the config and the agents; tests add gateway and tools.
    pub fn builder(self) -> OrchestratorBuilder {
        Orchestrator::builder(self.cfg).agents(self.agents)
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

    pub fn config_with_tools(&self, root_tools: Vec<&str>, worker_tools: Vec<&str>) -> Setup {
        let mut root = AgentDefinition::new("root", "fake", "model-x")
            .with_mode(AgentMode::Primary)
            .with_instructions(ROOT_MARK);
        if !root_tools.is_empty() {
            root = root.with_allowed_tools(root_tools);
        }
        let mut worker = AgentDefinition::new("worker", "fake", "model-x")
            .with_mode(AgentMode::Subagent)
            .with_description("Worker subagent for heavy artifact workloads")
            .with_instructions(WORKER_MARK);
        if !worker_tools.is_empty() {
            worker = worker.with_allowed_tools(worker_tools);
        }
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(40);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        Setup {
            cfg,
            agents: vec![root, worker],
        }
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

pub fn bob() -> CallerContext {
    CallerContext::new("bob", "ws1")
}

pub fn tool_err(code: &str, message: impl Into<String>) -> ToolError {
    ToolError {
        code: code.to_string(),
        message: message.into(),
    }
}

pub async fn wait_terminal(o: &Orchestrator, c: &CallerContext, s: &str, t: &str) -> AgentResult {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let r = o.sessions().result(c, s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for terminal result of ({s}, {t})"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
