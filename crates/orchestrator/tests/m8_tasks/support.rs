use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, FeedItem, Orchestrator, OrchestratorConfig, Task, TaskEvent,
    TaskStatus, TaskSubscription,
};
use std::sync::Arc;
use std::time::Duration;

pub struct Env {
    pub dir: tempfile::TempDir,
}

impl Env {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    pub fn config(&self) -> OrchestratorConfig {
        let mut cfg = OrchestratorConfig::new(self.dir.path().join("store"));
        cfg.runtime.supervisor_sweep = Duration::from_millis(50);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        cfg.runtime.snapshot_refresh = Duration::from_millis(50);
        cfg
    }

    pub fn agents() -> Vec<AgentDefinition> {
        vec![
            AgentDefinition::new("root", "fake", "m").with_mode(AgentMode::Primary),
            AgentDefinition::new("worker", "fake", "m").with_mode(AgentMode::All),
            AgentDefinition::new("sub", "fake", "m").with_mode(AgentMode::Subagent),
        ]
    }

    pub async fn build(&self, gw: &Arc<ScriptedGateway>) -> Orchestrator {
        Orchestrator::builder(self.config())
            .gateway(gw.clone())
            .agents(Self::agents())
            .build()
            .await
            .unwrap()
    }
}

pub async fn terminal(sub: &mut TaskSubscription, task_id: &str) -> Task {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), sub.recv()).await {
            Ok(Some(FeedItem::Task(TaskEvent::Terminal { task }))) if task.id == task_id => {
                return task;
            }
            Ok(Some(_)) => {}
            other => panic!("no terminal event: {other:?}"),
        }
    }
}

pub async fn wait_status(o: &Orchestrator, id: &str, want: TaskStatus) -> Task {
    let scope = orchestrator::ScopeFilter::Any;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let t = o.tasks().get(id, &scope).await.unwrap();
        if t.status == want {
            return t;
        }
        assert!(tokio::time::Instant::now() < deadline, "stuck at {t:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
