use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, CreateTask, HostTool, Orchestrator, OrchestratorBuilder,
    OrchestratorConfig, ScopeFilter, Task, TaskRecipe, TaskRecipeRequest, TaskStatus,
};
use serde_json::{Value, json};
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
        // Above the voice budget, so a slow tool uses up the budget instead of timing out.
        cfg.runtime.tool_timeout = Duration::from_secs(600);
        cfg.runtime.shutdown_grace = Duration::from_secs(5);
        cfg.runtime.snapshot_refresh = Duration::from_millis(50);
        cfg
    }

    /// Builder with the host agents `daily_root` (followups) and `recipe_worker` (sub-agent).
    pub fn builder(
        &self,
        gateway: &Arc<ScriptedGateway>,
        recipes: Vec<Arc<dyn TaskRecipe>>,
        tools: Vec<Arc<dyn HostTool>>,
    ) -> OrchestratorBuilder {
        let mut config = self.config();
        config.default_root_agent = Some("daily_root".into());
        let mut worker = AgentDefinition::new("recipe_worker", "fake", "m")
            .with_mode(AgentMode::Subagent)
            .with_allowed_tools(["recipe_topic_selection_complete"]);
        worker.limits.fast_retries = 0;
        Orchestrator::builder(config)
            .gateway(gateway.clone())
            .agents(vec![
                AgentDefinition::new("daily_root", "fake", "m").with_mode(AgentMode::Primary),
                worker,
            ])
            .recipes(recipes)
            .host_tools(vec![Arc::new(super::tools::RecipeTopicCompletionTool)])
            .host_tools(tools)
    }
}

pub fn recipe_task(id: &str, params: Value) -> CreateTask {
    let mut req = CreateTask::new("", "");
    req.recipe = Some(TaskRecipeRequest {
        id: id.into(),
        params,
    });
    req
}

pub fn empty_params() -> Value {
    json!({})
}

pub async fn wait_for_status(o: &Orchestrator, id: &str, want: TaskStatus) -> Task {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let task = o.tasks().get(id, &ScopeFilter::Any).await.unwrap();
        if task.status == want {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Task did not reach {want:?}: {task:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub async fn wait_for_count(calls: &std::sync::atomic::AtomicUsize, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while calls.load(std::sync::atomic::Ordering::SeqCst) < expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "tool call did not start"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
