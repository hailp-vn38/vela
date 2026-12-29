use jiff::{Timestamp, civil::date, tz::TimeZone};
use orchestrator::test_support::{FakeClock, ScriptedGateway};
use orchestrator::{
    AgentDefinition, AgentMode, Orchestrator, OrchestratorConfig, ScopeFilter, Task, TaskFilter,
};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub const TICK: Duration = Duration::from_millis(10);

pub fn at(h: i8, m: i8) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(date(2026, 1, 1).at(h, m, 0, 0))
        .unwrap()
}

pub fn config(dir: &Path, tick: Duration) -> OrchestratorConfig {
    let mut cfg = OrchestratorConfig::new(dir.join("store"));
    cfg.runtime.supervisor_sweep = Duration::from_millis(50);
    cfg.runtime.shutdown_grace = Duration::from_secs(5);
    cfg.runtime.snapshot_refresh = Duration::from_millis(50);
    cfg.scheduler_tick = tick;
    cfg
}

pub async fn build(
    dir: &Path,
    gw: &Arc<ScriptedGateway>,
    clock: &Arc<FakeClock>,
    tick: Duration,
) -> Orchestrator {
    Orchestrator::builder(config(dir, tick))
        .gateway(gw.clone())
        .agents(vec![
            AgentDefinition::new("root", "fake", "m").with_mode(AgentMode::Primary),
            AgentDefinition::new("sub", "fake", "m").with_mode(AgentMode::Subagent),
        ])
        .clock(clock.clone())
        .build()
        .await
        .unwrap()
}

pub async fn all_tasks(o: &Orchestrator) -> Vec<Task> {
    let filter = TaskFilter {
        scope: ScopeFilter::Any,
        ..TaskFilter::default()
    };
    o.tasks().list(&filter).await.unwrap().items
}

/// Waits (polling, at most 5 s) until `check` returns a value.
pub async fn until<T, F, Fut>(mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "condition not reached"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Lets the loop run a few ticks.
pub async fn settle() {
    tokio::time::sleep(TICK * 5).await;
}
