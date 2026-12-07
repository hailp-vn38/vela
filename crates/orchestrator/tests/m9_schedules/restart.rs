use super::support::*;
use orchestrator::test_support::{FakeClock, ScriptedGateway};
use orchestrator::{CreateSchedule, ScheduleStatus, ScopeFilter};
use std::sync::Arc;
use std::time::Duration;

fn spawn_in(secs: u64) -> CreateSchedule {
    let mut req = CreateSchedule::scheduled_task("job", "go", "root");
    req.delay_seconds = Some(secs);
    req
}

#[tokio::test]
async fn shutdown_stops_scheduler_loop() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    // A tick of an hour: shutdown must wake the loop instead of waiting for it.
    let o = build(dir.path(), &gw, &clock, Duration::from_secs(3600)).await;
    o.schedules().create(spawn_in(60)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), o.shutdown())
        .await
        .unwrap()
        .unwrap();
    // A schedule created after shutdown is refused: the loop is gone and so is admission.
    assert!(o.schedules().create(spawn_in(60)).await.is_err());
}

#[tokio::test]
async fn restart_does_not_double_fire() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("once");
    gw.push_text("never");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let mut req = spawn_in(0);
    req.delay_seconds = None;
    req.cron_expr = Some("0 * * * *".into());
    let schedule = o.schedules().create(req).await.unwrap();
    clock.set(at(1, 0));
    until(|| async { (all_tasks(&o).await.len() == 1).then_some(()) }).await;
    o.shutdown().await.unwrap();

    let o = build(dir.path(), &gw, &clock, TICK).await;
    settle().await;
    assert_eq!(all_tasks(&o).await.len(), 1);
    let after = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(after.next_due_at, Some(at(2, 0).timestamp_millis()));
    o.shutdown().await.unwrap();
}

/// The previous engine ran a one-shot that came due while the process was down at the next
/// start; so does this one.
#[tokio::test]
async fn overdue_one_shot_fires_on_startup() {
    let dir = tempfile::tempdir().unwrap();
    let gw = ScriptedGateway::new();
    gw.push_text("late");
    let clock = Arc::new(FakeClock::new(at(0, 0)));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    let schedule = o.schedules().create(spawn_in(60)).await.unwrap();
    o.shutdown().await.unwrap();

    clock.set(at(5, 0));
    let o = build(dir.path(), &gw, &clock, TICK).await;
    until(|| async { (all_tasks(&o).await.len() == 1).then_some(()) }).await;
    let after = o
        .schedules()
        .get(&schedule.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(after.status, ScheduleStatus::Completed);
    assert_eq!(after.last_run_at, Some(at(5, 0).timestamp_millis()));
    o.shutdown().await.unwrap();
}
