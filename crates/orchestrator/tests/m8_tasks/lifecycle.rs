use super::support::*;
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    CreateTask, FeedItem, GatewayError, Orchestrator, PageRequest, ScopeFilter, TaskEvent,
    TaskFilter, TaskScope, TaskSource, TaskStatus,
};
use std::time::Duration;

#[tokio::test]
async fn create_runs_to_completion_with_detail_history_and_delete() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("done");
    let o = env.build(&gw).await;
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let mut req = CreateTask::new("title", "do it");
    req.references = vec!["[[concepts/dca]]".into()];
    let task = o.tasks().create(req).await.unwrap();
    assert_eq!(task.agent_id, "root");
    assert_eq!(task.references, vec!["[[concepts/dca]]".to_owned()]);
    let done = terminal(&mut sub, &task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.output_preview.as_deref(), Some("done"));

    let any = ScopeFilter::default();
    let detail = o.tasks().detail(&task.id, &any).await.unwrap();
    assert!(detail.family.is_some());
    let hist = o
        .tasks()
        .agent_history(&task.id, &any, PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(hist.items.len(), 2);

    o.tasks().delete(&task.id, &any).await.unwrap();
    assert!(o.tasks().get(&task.id, &any).await.is_err());
    let caller = TaskScope::default().to_caller_context();
    assert!(o.sessions().get(&caller, &task.session_id).await.is_err());
    let mut saw = false;
    while let Ok(Some(item)) = tokio::time::timeout(Duration::from_millis(500), sub.recv()).await {
        saw |= matches!(item, FeedItem::Task(TaskEvent::Deleted { .. }));
    }
    assert!(saw, "Deleted event");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn followup_runs_as_second_turn() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_text("first");
    gw.push_text("second");
    let o = env.build(&gw).await;
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let task = o.tasks().create(CreateTask::new("t", "go")).await.unwrap();
    terminal(&mut sub, &task.id).await;
    let fu = o
        .tasks()
        .send_followup(&task.id, &ScopeFilter::default(), "more")
        .await
        .unwrap();
    assert_eq!(fu.task_id, task.id);
    let done = terminal(&mut sub, &task.id).await;
    assert_eq!(done.output_preview.as_deref(), Some("second"));
    let detail = o
        .tasks()
        .detail(&task.id, &ScopeFilter::default())
        .await
        .unwrap();
    assert_eq!(detail.followups.len(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn task_waits_then_completes_after_resume() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_error(GatewayError::Timeout);
    gw.push_text("after resume");
    let mut agents = Env::agents();
    agents[0].limits.fast_retries = 0;
    let o = orchestrator::Orchestrator::builder(env.config())
        .gateway(gw.clone())
        .agents(agents)
        .build()
        .await
        .unwrap();
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let task = o.tasks().create(CreateTask::new("t", "go")).await.unwrap();
    let waiting = wait_status(&o, &task.id, TaskStatus::Waiting).await;
    assert_eq!(waiting.wait_reason.as_deref(), Some("PROVIDER_TIMEOUT"));
    assert!(waiting.next_attempt_at.is_some());
    let resumed = o
        .tasks()
        .resume_waiting(&task.id, &ScopeFilter::default())
        .await
        .unwrap();
    assert!(resumed.wait_reason.is_none());
    let done = terminal(&mut sub, &task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_marks_task_cancelled() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    gw.push_text("never");
    let o = env.build(&gw).await;
    let task = o.tasks().create(CreateTask::new("t", "go")).await.unwrap();
    let cancelled = o
        .tasks()
        .cancel(&task.id, &ScopeFilter::default())
        .await
        .unwrap();
    assert_eq!(cancelled.status, TaskStatus::Cancelled);
    assert_eq!(cancelled.error_code.as_deref(), Some("CANCELLED"));
    gw.release();
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn watcher_projects_message_and_tool_progress() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.hold();
    gw.push_text("only answer");
    // Settle only on the run's terminal event, which follows `message.committed` in the feed: a
    // periodic refresh can see the finished run in the store before its events are published.
    let mut cfg = env.config();
    cfg.runtime.snapshot_refresh = Duration::from_secs(60);
    let o = Orchestrator::builder(cfg)
        .gateway(gw.clone())
        .agents(Env::agents())
        .build()
        .await
        .unwrap();
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let task = o.tasks().create(CreateTask::new("t", "go")).await.unwrap();
    // Execution events are hints: let the watcher attach before the run produces any.
    tokio::time::sleep(Duration::from_millis(200)).await;
    gw.release();
    let mut committed = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(10), sub.recv()).await {
            Ok(Some(FeedItem::Task(TaskEvent::Execution { event, .. })))
                if event.event_type == "message.committed" =>
            {
                committed.push(event.payload["text"].as_str().unwrap_or("").to_owned());
            }
            Ok(Some(FeedItem::Task(TaskEvent::Terminal { task: t }))) if t.id == task.id => break,
            Ok(Some(_)) => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(
        committed.contains(&"only answer".to_owned()),
        "{committed:?}"
    );
    let _ = TaskFilter::default();
    let _ = TaskSource::Api;
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn prune_deletes_old_finished_tasks_but_keeps_the_newest_of_each_key() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let o = env.build(&gw).await;
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let mut ids = Vec::new();
    for key in [None, Some("ingest:a"), Some("ingest:a")] {
        gw.push_text("done");
        let mut req = CreateTask::new("t", "go");
        req.dedupe_key = key.map(str::to_owned);
        let task = o.tasks().create(req).await.unwrap();
        terminal(&mut sub, &task.id).await;
        ids.push(task.id);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let day = Duration::from_secs(24 * 3600);
    assert_eq!(o.tasks().prune(day, 1).await.unwrap(), 0);
    assert_eq!(o.tasks().prune(Duration::ZERO, 1).await.unwrap(), 2);
    let left = o.tasks().list(&TaskFilter::default()).await.unwrap().items;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, ids[2]);
    o.shutdown().await.unwrap();
}
