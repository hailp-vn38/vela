use super::support::*;
use orchestrator::test_support::{FakeClock, ScriptedGateway};
use orchestrator::{
    CreateSchedule, ErrorCode, ScheduleActionKind, ScheduleFilter, ScheduleStatus, ScopeFilter,
    TaskScope,
};
use std::sync::Arc;
use std::time::Duration;

fn reminder_in(title: &str, secs: u64) -> CreateSchedule {
    let mut req = CreateSchedule::reminder(title, "");
    req.due_at_iso = None;
    req.delay_seconds = Some(secs);
    req
}

#[tokio::test]
async fn paused_schedule_does_not_fire() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let schedule = o
        .schedules()
        .create(reminder_in("later", 60))
        .await
        .unwrap();
    let paused = o
        .schedules()
        .pause(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(paused.status, ScheduleStatus::Paused);

    clock.advance(Duration::from_secs(120));
    settle().await;
    let still = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(still.status, ScheduleStatus::Paused);
    assert_eq!(still.last_run_at, None);

    // Resuming a one-shot whose time has passed fires it right away.
    o.schedules()
        .resume(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    let fired = until(|| async {
        let s = o
            .schedules()
            .get(&schedule.id, &ScopeFilter::Any)
            .await
            .unwrap();
        (s.status == ScheduleStatus::Completed).then_some(s)
    })
    .await;
    assert_eq!(fired.last_run_at, Some(at(0, 2).timestamp_millis()));
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn complete_stops_a_schedule_and_keeps_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &ScriptedGateway::new(), &clock, TICK).await;
    let schedule = o.schedules().create(reminder_in("x", 60)).await.unwrap();
    let done = o
        .schedules()
        .complete(&schedule.id, Some("handled by hand"), &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(done.status, ScheduleStatus::Completed);
    assert_eq!(done.resolution_note.as_deref(), Some("handled by hand"));
    clock.advance(Duration::from_secs(120));
    settle().await;
    let after = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(after.last_run_at, None);
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn scope_isolates_schedules() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &ScriptedGateway::new(), &clock, TICK).await;
    let mut req = reminder_in("bob's", 60);
    req.scope = TaskScope::new("bob", "ws");
    let theirs = o.schedules().create(req).await.unwrap();
    let mine = o.schedules().create(reminder_in("mine", 30)).await.unwrap();

    let own = ScopeFilter::Of(TaskScope::default());
    let err = o.schedules().get(&theirs.id, &own).await.unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
    assert_eq!(
        o.schedules()
            .pause(&theirs.id, &own)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::NotFound
    );
    assert_eq!(
        o.schedules()
            .delete(&theirs.id, &own)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::NotFound
    );

    let listed = o
        .schedules()
        .list(&ScheduleFilter::default())
        .await
        .unwrap();
    assert_eq!(
        listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        [mine.id.as_str()]
    );
    let all = ScheduleFilter {
        scope: ScopeFilter::Any,
        ..ScheduleFilter::default()
    };
    let listed = o.schedules().list(&all).await.unwrap();
    // Soonest due first.
    assert_eq!(listed[0].id, mine.id);
    assert_eq!(listed.len(), 2);
    let spawn_only = ScheduleFilter {
        action_kind: Some(ScheduleActionKind::SpawnTask),
        ..all
    };
    assert!(o.schedules().list(&spawn_only).await.unwrap().is_empty());
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn create_rejects_bad_input_and_delete_unlinks_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("ran");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let invalid =
        |err: orchestrator::OrchestratorError| assert_eq!(err.code(), ErrorCode::InvalidInput);

    invalid(
        o.schedules()
            .create(reminder_in("  ", 1))
            .await
            .unwrap_err(),
    );
    let mut no_time = reminder_in("t", 1);
    no_time.delay_seconds = None;
    invalid(o.schedules().create(no_time).await.unwrap_err());
    let mut bad_tz = reminder_in("t", 1);
    bad_tz.timezone = Some("Mars/Base".into());
    invalid(o.schedules().create(bad_tz).await.unwrap_err());
    let mut bad_cron = reminder_in("t", 1);
    bad_cron.cron_expr = Some("not a cron".into());
    invalid(o.schedules().create(bad_cron).await.unwrap_err());
    invalid(
        o.schedules()
            .create(CreateSchedule::scheduled_task("t", "p", "missing"))
            .await
            .unwrap_err(),
    );
    invalid(
        o.schedules()
            .create(CreateSchedule::scheduled_task("t", "p", "sub"))
            .await
            .unwrap_err(),
    );

    let mut req = CreateSchedule::scheduled_task("job", "p", "root");
    req.delay_seconds = Some(0);
    let schedule = o.schedules().create(req).await.unwrap();
    let task = until(|| async { all_tasks(&o).await.into_iter().next() }).await;
    assert_eq!(task.schedule_id.as_deref(), Some(schedule.id.as_str()));
    o.schedules()
        .delete(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    let task = o.tasks().get(&task.id, &ScopeFilter::Any).await.unwrap();
    assert_eq!(task.schedule_id, None);
    o.shutdown().await.unwrap();
}
