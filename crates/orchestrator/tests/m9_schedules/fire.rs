use super::support::*;
use orchestrator::test_support::{FakeClock, ScriptedGateway};
use orchestrator::{
    CreateSchedule, FeedItem, ScheduleSessionMode, ScheduleStatus, ScopeFilter, TaskEvent,
    TaskScope, TaskSource, TaskStatus,
};
use std::sync::Arc;
use std::time::Duration;

fn spawn_after(title: &str, secs: u64) -> CreateSchedule {
    let mut req = CreateSchedule::scheduled_task(title, "do the thing", "root");
    req.delay_seconds = Some(secs);
    req
}

#[tokio::test]
async fn one_shot_fires_once_when_due() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("done");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let schedule = o.schedules().create(spawn_after("once", 60)).await.unwrap();
    assert_eq!(schedule.status, ScheduleStatus::Pending);
    assert_eq!(schedule.next_due_at, Some(at(0, 1).timestamp_millis()));

    settle().await;
    assert!(all_tasks(&o).await.is_empty(), "fired before it was due");

    clock.advance(Duration::from_secs(60));
    let tasks = until(|| async {
        let tasks = all_tasks(&o).await;
        (!tasks.is_empty()).then_some(tasks)
    })
    .await;
    settle().await;
    assert_eq!(all_tasks(&o).await.len(), 1);
    let task = &tasks[0];
    assert_eq!(task.source, TaskSource::Schedule);
    assert_eq!(task.schedule_id.as_deref(), Some(schedule.id.as_str()));
    assert_eq!(task.instructions, "do the thing");

    let after = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(after.status, ScheduleStatus::Completed);
    assert_eq!(after.next_due_at, None);
    assert_eq!(after.last_task_id.as_deref(), Some(task.id.as_str()));
    assert_eq!(after.last_run_at, Some(at(0, 1).timestamp_millis()));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn reminder_emits_event_and_no_task() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let mut sub = o.tasks().subscribe(TaskScope::default()).unwrap();
    let mut req = CreateSchedule::reminder("water plants", "2026-01-01T00:01:00Z");
    req.notes = Some("  the ferns  ".into());
    let schedule = o.schedules().create(req).await.unwrap();
    assert_eq!(schedule.notes.as_deref(), Some("the ferns"));

    clock.advance(Duration::from_secs(60));
    let event = loop {
        match tokio::time::timeout(Duration::from_secs(5), sub.recv()).await {
            Ok(Some(FeedItem::Task(TaskEvent::ReminderDue { schedule }))) => break schedule,
            Ok(Some(_)) => {}
            other => panic!("no reminder event: {other:?}"),
        }
    };
    assert_eq!(event.id, schedule.id);
    assert_eq!(event.status, ScheduleStatus::Completed);
    assert_eq!(event.last_run_at, Some(at(0, 1).timestamp_millis()));
    assert!(all_tasks(&o).await.is_empty());
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn cron_next_due_follows_timezone() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("one");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let mut req = spawn_after("morning", 0);
    req.delay_seconds = None;
    req.cron_expr = Some("0 8 * * *".into());
    req.timezone = Some("Asia/Ho_Chi_Minh".into());
    let schedule = o.schedules().create(req).await.unwrap();
    // 08:00 in Ho Chi Minh (UTC+7) is 01:00 UTC.
    assert_eq!(schedule.status, ScheduleStatus::Active);
    assert_eq!(schedule.next_due_at, Some(at(1, 0).timestamp_millis()));

    clock.set(at(1, 0));
    let fired = until(|| async {
        let s = o
            .schedules()
            .get(&schedule.id, &ScopeFilter::Any)
            .await
            .unwrap();
        s.last_run_at.is_some().then_some(s)
    })
    .await;
    assert_eq!(fired.status, ScheduleStatus::Active);
    let next_day = at(1, 0).timestamp_millis() + 24 * 3600 * 1000;
    assert_eq!(fired.next_due_at, Some(next_day));
    assert_eq!(all_tasks(&o).await.len(), 1);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn reuse_session_submits_every_fire_into_one_session() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("first");
    gw.push_text("second");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let mut req = spawn_after("hourly", 0);
    req.delay_seconds = None;
    req.cron_expr = Some("0 * * * *".into());
    req.session_mode = ScheduleSessionMode::ReuseSession;
    let schedule = o.schedules().create(req).await.unwrap();

    clock.set(at(1, 0));
    let first = until(|| async { all_tasks(&o).await.into_iter().next() }).await;
    super::support::until(|| async {
        let t = o.tasks().get(&first.id, &ScopeFilter::Any).await.unwrap();
        (t.status == TaskStatus::Completed).then_some(())
    })
    .await;
    clock.set(at(2, 0));
    let tasks = until(|| async {
        let tasks = all_tasks(&o).await;
        (tasks.len() == 2).then_some(tasks)
    })
    .await;
    assert_eq!(tasks[0].session_id, tasks[1].session_id);
    let after = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(
        after.reused_session_id.as_deref(),
        Some(first.session_id.as_str())
    );
    o.shutdown().await.unwrap();
}
