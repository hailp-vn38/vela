use super::recipes_agent::RetryRecipe;
use super::recipes_tool::ToolsOnceRecipe;
use super::support::*;
use super::tools::{RecipeReadTool, SlowBudgetTool, SlowTool};
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{GatewayError, InvocationStatus, ScopeFilter, TaskSource, TaskStatus};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[tokio::test]
async fn recipe_waits_on_agent_rate_limit_and_resumes_without_repeating_completed_tool_step() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let reads = Arc::new(AtomicUsize::new(0));
    let o = env
        .builder(
            &gw,
            vec![Arc::new(RetryRecipe)],
            vec![Arc::new(RecipeReadTool(reads.clone()))],
        )
        .build()
        .await
        .unwrap();
    gw.push_error(GatewayError::RateLimited {
        retry_after_secs: Some(60),
    });

    let created = o
        .tasks()
        .create(recipe_task("retry_recipe", empty_params()))
        .await
        .unwrap();
    wait_for_status(&o, &created.id, TaskStatus::Waiting).await;
    assert_eq!(reads.load(Ordering::SeqCst), 1);

    gw.push_text("analysis complete");
    o.tasks()
        .resume_waiting(&created.id, &ScopeFilter::Any)
        .await
        .unwrap();
    let done = wait_for_status(&o, &created.id, TaskStatus::Completed).await;
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "the completed tool step is not repeated"
    );
    assert_eq!(done.output_preview.as_deref(), Some("recipe complete"));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn recipe_uses_the_shared_voice_job_budget_and_keeps_its_partial_result() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let recipe = Arc::new(ToolsOnceRecipe {
        id: "budget_recipe",
        tools: &["slow_budget_tool"],
        answer: "partial recipe result",
        max_steps: 3,
    });
    let o = env
        .builder(
            &gw,
            vec![recipe],
            vec![Arc::new(SlowBudgetTool(calls.clone()))],
        )
        .build()
        .await
        .unwrap();

    tokio::time::pause();
    let mut req = recipe_task("budget_recipe", empty_params());
    req.source = TaskSource::Voice;
    let task = o.tasks().create(req).await.unwrap();
    let started = std::time::Instant::now();
    let stopped = loop {
        let current = o.tasks().get(&task.id, &ScopeFilter::Any).await.unwrap();
        if current.status.is_terminal() {
            break current;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "did not stop: {current:?}"
        );
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    assert_eq!(stopped.status, TaskStatus::Stopped, "{stopped:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(stopped.error_code.as_deref(), Some("BUDGET_EXHAUSTED"));
    assert_eq!(
        stopped.output_preview.as_deref(),
        Some("partial recipe result")
    );

    let family = o
        .tasks()
        .detail(&task.id, &ScopeFilter::Any)
        .await
        .unwrap()
        .family
        .unwrap();
    let run = family.root.latest_run.as_ref().unwrap();
    assert_eq!((run.input_tokens, run.output_tokens), (0, 0));
    let invocation = family
        .root
        .invocations
        .iter()
        .find(|inv| inv.tool_name == "slow_budget_tool")
        .expect("the completed partial result is visible");
    assert_eq!(invocation.status, InvocationStatus::Completed);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancelling_a_recipe_stops_the_active_tool_before_the_next_batch_call() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let started = Arc::new(AtomicUsize::new(0));
    let stopped = Arc::new(AtomicUsize::new(0));
    let slow = |name| -> Arc<SlowTool> {
        Arc::new(SlowTool {
            name,
            started: started.clone(),
            stopped: stopped.clone(),
        })
    };
    let recipe = Arc::new(ToolsOnceRecipe {
        id: "batch_recipe",
        tools: &["slow_a", "slow_b"],
        answer: "batch complete",
        max_steps: 3,
    });
    let o = env
        .builder(&gw, vec![recipe], vec![slow("slow_a"), slow("slow_b")])
        .build()
        .await
        .unwrap();
    let task = o
        .tasks()
        .create(recipe_task("batch_recipe", empty_params()))
        .await
        .unwrap();

    wait_for_count(&started, 1).await;
    o.tasks().cancel(&task.id, &ScopeFilter::Any).await.unwrap();
    wait_for_status(&o, &task.id, TaskStatus::Cancelled).await;
    // Read-only calls of one batch run side by side, so both may have started; each one that
    // started is stopped, and nothing runs after the cancel.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started_n = started.load(Ordering::SeqCst);
    assert!(started_n >= 1);
    assert_eq!(stopped.load(Ordering::SeqCst), started_n);
    o.shutdown().await.unwrap();
}
