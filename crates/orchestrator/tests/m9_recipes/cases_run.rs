use super::recipes_agent::TypedAgentStepRecipe;
use super::recipes_tool::{CompactionPlaylistRecipe, ToolsOnceRecipe};
use super::support::*;
use super::tools::{Ledger, PlaylistTool, VIDEO_IDS};
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{MessageRole, PageRequest, ScopeFilter, TaskScope, TaskStatus};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const COMPLETE: &str = "recipe_topic_selection_complete";

fn push_selection(gw: &ScriptedGateway, call_id: &str, topic: &str) {
    gw.push_tool_calls(
        "",
        vec![(
            call_id,
            COMPLETE,
            json!({"domain":"technology","topic":topic}),
        )],
    );
    gw.push_text(json!({"domain":"technology","topic":topic}).to_string());
}

#[tokio::test]
async fn agent_step_accepts_corrects_once_and_stops_after_two_invalid_outputs() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env
        .builder(&gw, vec![Arc::new(TypedAgentStepRecipe)], vec![])
        .build()
        .await
        .unwrap();

    push_selection(&gw, "complete-valid", "machine-learning");
    let done = o
        .tasks()
        .create(recipe_task("typed_agent_step", empty_params()))
        .await
        .unwrap();
    wait_for_status(&o, &done.id, TaskStatus::Completed).await;
    assert_eq!(gw.requests().len(), 2);

    push_selection(&gw, "complete-invalid", "Bad Topic");
    push_selection(&gw, "complete-corrected", "machine-learning");
    let corrected = o
        .tasks()
        .create(recipe_task("typed_agent_step", empty_params()))
        .await
        .unwrap();
    wait_for_status(&o, &corrected.id, TaskStatus::Completed).await;
    let requests = gw.requests();
    assert_eq!(requests.len(), 6);
    assert!(
        requests[4]
            .messages
            .last()
            .unwrap()
            .text
            .contains("INVALID_AGENT_STEP_OUTPUT")
    );

    push_selection(&gw, "complete-invalid-again", "Bad Topic");
    push_selection(&gw, "complete-invalid-resume", "Bad Topic");
    let failed = o
        .tasks()
        .create(recipe_task("typed_agent_step", empty_params()))
        .await
        .unwrap();
    wait_for_status(&o, &failed.id, TaskStatus::Failed).await;
    let detail = o
        .tasks()
        .detail(&failed.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(
        detail.task.error_code.as_deref(),
        Some("RECIPE_STEP_FAILED")
    );
    assert_eq!(
        gw.requests().len(),
        10,
        "a second invalid output must not start another agent loop"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn playlist_compacts_transcripts_and_uses_the_ledger_for_the_next_batch() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let ledger = Arc::new(Ledger::default());
    let saw_summary = Arc::new(AtomicBool::new(false));
    let tool = |name| -> Arc<PlaylistTool> {
        Arc::new(PlaylistTool {
            name,
            ledger: ledger.clone(),
            fetch_bytes: 6_000,
        })
    };
    let recipe = Arc::new(CompactionPlaylistRecipe {
        saw_summary: saw_summary.clone(),
    });
    let o = env
        .builder(
            &gw,
            vec![recipe],
            vec![tool("collection_status"), tool("yt_fetch_transcript")],
        )
        .recipe_context_limit_tokens(2_000)
        .build()
        .await
        .unwrap();

    let created = o
        .tasks()
        .create(recipe_task("compaction_playlist", empty_params()))
        .await
        .unwrap();
    let task = wait_for_status(&o, &created.id, TaskStatus::Completed).await;

    let fetched = ledger.fetched.lock().unwrap().clone();
    assert_eq!(fetched, VIDEO_IDS.into_iter().map(str::to_owned).collect());
    assert_eq!(
        *ledger.remaining_observations.lock().unwrap(),
        vec![4, 2, 0],
        "the recipe must ask the ledger for each next batch after compaction"
    );
    assert!(
        saw_summary.load(Ordering::SeqCst),
        "large tool output must trigger compaction"
    );
    assert_eq!(
        task.output_preview.as_deref(),
        Some("Fetched 4 playlist transcripts.")
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn stopped_recipe_followup_uses_one_separate_session_with_pinned_recipe_context() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let ledger = Arc::new(Ledger::default());
    let status = Arc::new(PlaylistTool {
        name: "collection_status",
        ledger,
        fetch_bytes: 100,
    });
    // One step: the recipe stops after its first tool call, before it can complete.
    let recipe = Arc::new(ToolsOnceRecipe {
        id: "stopper",
        tools: &["collection_status"],
        answer: "done",
        max_steps: 1,
    });
    let o = env
        .builder(&gw, vec![recipe], vec![status])
        .build()
        .await
        .unwrap();
    let any = ScopeFilter::Any;
    let caller = TaskScope::default().to_caller_context();
    let user_texts = |session: String| {
        let o = &o;
        let caller = caller.clone();
        async move {
            let page = o
                .sessions()
                .history(&caller, &session, PageRequest::first(50))
                .await
                .unwrap();
            page.items
                .into_iter()
                .filter(|m| m.role == MessageRole::User)
                .map(|m| m.text)
                .collect::<Vec<_>>()
        }
    };

    let task = o
        .tasks()
        .create(recipe_task("stopper", json!({"limit": 4})))
        .await
        .unwrap();
    wait_for_status(&o, &task.id, TaskStatus::Stopped).await;
    let before = o.tasks().detail(&task.id, &any).await.unwrap();
    let progress_before = before.recipe.clone().expect("pinned recipe progress");

    o.tasks()
        .send_followup(&task.id, &any, "What was collected?")
        .await
        .unwrap();
    wait_for_status(&o, &task.id, TaskStatus::Completed).await;
    let after = o.tasks().detail(&task.id, &any).await.unwrap();
    assert_eq!(
        after.recipe,
        Some(progress_before.clone()),
        "followup must preserve recipe progress"
    );
    assert_eq!(
        after.task.session_id, task.session_id,
        "the recipe root session stays pinned"
    );
    let followup_session = after
        .task
        .followup_session_id
        .clone()
        .expect("separate followup session");
    assert_ne!(followup_session, task.session_id);

    let prompts = user_texts(followup_session.clone()).await;
    assert_eq!(prompts.len(), 1);
    let context: serde_json::Value = serde_json::from_str(&prompts[0]).unwrap();
    let pinned = &context["task_recipe_followup"];
    assert_eq!(
        pinned["recipe"],
        json!({"id": "stopper", "version": 1, "params": {"limit": 4}})
    );
    assert_eq!(
        pinned["progress"],
        serde_json::to_value(&progress_before.progress).unwrap()
    );
    assert!(pinned["artifacts"].is_array());
    assert_eq!(context["followup"], "What was collected?");

    o.tasks()
        .send_followup(&task.id, &any, "Continue from the same context.")
        .await
        .unwrap();
    wait_for_status(&o, &task.id, TaskStatus::Completed).await;
    let again = o.tasks().detail(&task.id, &any).await.unwrap();
    assert_eq!(
        again.task.followup_session_id,
        Some(followup_session.clone()),
        "later followups reuse it"
    );
    assert_eq!(user_texts(followup_session).await.len(), 2);
    assert_eq!(
        again.recipe, after.recipe,
        "a later followup must not change recipe progress"
    );
    assert_eq!(
        user_texts(task.session_id).await.len(),
        1,
        "followups never extend the recipe session"
    );
    o.shutdown().await.unwrap();
}
