use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, MessageRole, Orchestrator,
    OrchestratorConfig, PageRequest, RunStatus,
};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub const BASE: &str = include_str!("../../src/run/prompt/base_instructions.md");
pub const AGENT_PROMPT: &str = "You are the root test agent.";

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

    pub fn config(&self) -> OrchestratorConfig {
        let mut cfg = OrchestratorConfig::new(self.store());
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        cfg.runtime.page_size = 3;
        cfg
    }

    pub fn agents() -> Vec<AgentDefinition> {
        vec![
            AgentDefinition::new("root", "fake", "model-x")
                .with_mode(AgentMode::Primary)
                .with_instructions(AGENT_PROMPT),
            AgentDefinition::new("sub", "fake", "model-x").with_mode(AgentMode::Subagent),
        ]
    }

    pub async fn build(&self, gw: &Arc<ScriptedGateway>) -> Orchestrator {
        self.build_with(self.config(), Self::agents(), gw).await
    }

    pub async fn build_with(
        &self,
        cfg: OrchestratorConfig,
        agents: Vec<AgentDefinition>,
        gw: &Arc<ScriptedGateway>,
    ) -> Orchestrator {
        Orchestrator::builder(cfg)
            .gateway(gw.clone())
            .agents(agents)
            .build()
            .await
            .unwrap()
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

pub async fn wait_terminal(o: &Orchestrator, s: &str, t: &str) -> AgentResult {
    let started = std::time::Instant::now();
    loop {
        let r = o.sessions().result(&alice(), s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "run stuck: {r:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn wait_until(mut cond: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(tokio::time::Instant::now() < deadline, "condition not met");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn history_texts(o: &Orchestrator, s: &str) -> Vec<(MessageRole, String)> {
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let page = o
            .sessions()
            .history(
                &alice(),
                s,
                PageRequest {
                    cursor: cursor.clone(),
                    limit: 100,
                },
            )
            .await
            .unwrap();
        out.extend(page.items.into_iter().map(|m| (m.role, m.text)));
        match page.next_cursor {
            Some(n) => cursor = Some(n),
            None => return out,
        }
    }
}
