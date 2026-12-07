use super::recipes_tool::ToolsOnceRecipe;
use super::support::*;
use super::tools::RecoveryProbeTool;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    InvocationStatus, Orchestrator, ScopeFilter, TaskRecipe, TaskStatus, ToolEffect,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn durable(tool: &'static str) -> Arc<dyn TaskRecipe> {
    Arc::new(ToolsOnceRecipe {
        id: "durable_recipe",
        tools: Box::leak(Box::new([tool])),
        answer: "durable recipe complete",
        max_steps: 3,
    })
}

/// Starts the orchestrator on the shared store; `with_recipe` false simulates a build that no
/// longer declares the recipe.
async fn start(env: &Env, tool: &Arc<RecoveryProbeTool>, with_recipe: bool) -> Orchestrator {
    let recipes = if with_recipe {
        vec![durable(tool.name)]
    } else {
        vec![]
    };
    env.builder(&ScriptedGateway::new(), recipes, vec![tool.clone()])
        .build()
        .await
        .unwrap()
}

fn probe(name: &'static str, effect: ToolEffect) -> (Arc<RecoveryProbeTool>, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    (
        Arc::new(RecoveryProbeTool {
            name,
            effect,
            calls: calls.clone(),
        }),
        calls,
    )
}

#[tokio::test]
async fn read_only_recipe_step_replays_after_restart_and_finishes() {
    let env = Env::new();
    let (tool, calls) = probe("recover_read", ToolEffect::ReadOnly);
    let o = start(&env, &tool, true).await;
    let task = o
        .tasks()
        .create(recipe_task("durable_recipe", empty_params()))
        .await
        .unwrap();
    wait_for_count(&calls, 1).await;
    o.shutdown().await.unwrap();

    let o = start(&env, &tool, true).await;
    let done = wait_for_status(&o, &task.id, TaskStatus::Completed).await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        done.output_preview.as_deref(),
        Some("durable recipe complete")
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn mutating_recipe_step_is_not_replayed_after_restart() {
    let env = Env::new();
    let (tool, calls) = probe("recover_write", ToolEffect::Mutating);
    let o = start(&env, &tool, true).await;
    let task = o
        .tasks()
        .create(recipe_task("durable_recipe", empty_params()))
        .await
        .unwrap();
    wait_for_count(&calls, 1).await;
    o.shutdown().await.unwrap();

    let o = start(&env, &tool, true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let detail = o.tasks().detail(&task.id, &ScopeFilter::Any).await.unwrap();
    assert_eq!(detail.task.status, TaskStatus::Interrupted);
    let family = detail.family.unwrap();
    assert!(
        family
            .root
            .invocations
            .iter()
            .any(|inv| inv.tool_name == "recover_write"
                && inv.status == InvocationStatus::Interrupted)
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_recipe_missing_after_restart_is_not_resumed_and_the_tool_does_not_rerun() {
    let env = Env::new();
    let (tool, calls) = probe("recover_read", ToolEffect::ReadOnly);
    let o = start(&env, &tool, true).await;
    let task = o
        .tasks()
        .create(recipe_task("durable_recipe", empty_params()))
        .await
        .unwrap();
    wait_for_count(&calls, 1).await;
    o.shutdown().await.unwrap();

    let o = start(&env, &tool, false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the run is blocked, not replayed"
    );
    let task = o.tasks().get(&task.id, &ScopeFilter::Any).await.unwrap();
    assert!(!matches!(task.status, TaskStatus::Completed), "{task:?}");
    o.shutdown().await.unwrap();
}
