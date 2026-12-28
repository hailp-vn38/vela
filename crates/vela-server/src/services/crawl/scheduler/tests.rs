use super::*;
use chrono::{TimeZone, Utc};
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

use crate::services::crawl::{
    CrawlFlow, CrawlService, FlowOrigin,
    store::{CrawlRunRecord, StoredCrawlFlow},
};

fn flow(id: &str, schedule: &str, timezone: &str, enabled_at: Option<i64>) -> StoredCrawlFlow {
    let flow = CrawlFlow::from_json(
        &serde_json::json!({
            "id": id,
            "title": "Scheduler fixture",
            "allowed_hosts": ["example.com"],
            "schedule": schedule,
            "timezone": timezone,
            "auth": {"kind": "none"},
            "crawl": {
                "seeds": ["https://example.com/"],
                "scope": {"same_host": true},
                "max_pages": 1,
                "max_depth": 0,
                "min_host_delay_ms": 1000,
                "obey_robots": false
            }
        })
        .to_string(),
    )
    .expect("valid scheduler flow");
    StoredCrawlFlow {
        flow,
        origin: FlowOrigin::User,
        enabled: true,
        enabled_at,
    }
}

fn run(flow_id: &str, queued_at: i64) -> CrawlRunRecord {
    CrawlRunRecord {
        id: format!("{flow_id}-run"),
        flow_id: flow_id.to_owned(),
        trigger: "manual".to_owned(),
        status: "finished".to_owned(),
        queued_at,
        started_at: None,
        finished_at: None,
        stop_reason: None,
        changed: 0,
        unchanged: 0,
        failed: 0,
        error: None,
    }
}

fn utc(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
        .single()
        .expect("valid UTC fixture")
}

#[test]
fn schedules_a_flow_once_when_its_next_cron_time_is_due() {
    let flow = flow(
        "daily",
        "0 7 * * *",
        "UTC",
        Some(utc(2026, 1, 1, 6, 0, 0).timestamp()),
    );

    assert_eq!(
        due_flows(&[flow], &BTreeMap::new(), utc(2026, 1, 1, 7, 1, 0)),
        ["daily"]
    );
}

#[test]
fn leaves_a_flow_waiting_before_its_next_cron_time() {
    let flow = flow(
        "daily",
        "0 7 * * *",
        "UTC",
        Some(utc(2026, 1, 1, 6, 0, 0).timestamp()),
    );

    assert!(due_flows(&[flow], &BTreeMap::new(), utc(2026, 1, 1, 6, 59, 59)).is_empty());
}

#[test]
fn coalesces_multiple_missed_cron_times_into_one_run() {
    let flow = flow("minute", "* * * * *", "UTC", None);
    let latest_runs = BTreeMap::from([(
        "minute".to_owned(),
        run("minute", utc(2026, 1, 1, 10, 0, 0).timestamp()),
    )]);

    assert_eq!(
        due_flows(&[flow], &latest_runs, utc(2026, 1, 1, 10, 5, 0)),
        ["minute"]
    );
}

#[test]
fn calculates_cron_time_in_the_flows_timezone() {
    let flow = flow(
        "local-morning",
        "0 7 * * *",
        "Asia/Ho_Chi_Minh",
        Some(utc(2026, 1, 1, 23, 0, 0).timestamp()),
    );

    assert_eq!(
        due_flows(&[flow], &BTreeMap::new(), utc(2026, 1, 2, 0, 1, 0)),
        ["local-morning"]
    );
}

#[test]
fn a_new_flow_waits_for_the_cron_time_after_it_was_enabled() {
    let enabled_at = utc(2026, 1, 1, 10, 0, 0);
    let flow = flow("new-flow", "* * * * *", "UTC", Some(enabled_at.timestamp()));

    assert!(due_flows(&[flow], &BTreeMap::new(), utc(2026, 1, 1, 10, 0, 30)).is_empty());
}

#[test]
fn a_re_enabled_flow_waits_for_its_next_cron_time() {
    let enabled_at = utc(2026, 2, 1, 10, 0, 0);
    let flow = flow("daily", "0 7 * * *", "UTC", Some(enabled_at.timestamp()));
    let latest_runs = BTreeMap::from([(
        "daily".to_owned(),
        run("daily", utc(2026, 1, 1, 7, 0, 0).timestamp()),
    )]);
    let flows = [flow];

    assert!(due_flows(&flows, &latest_runs, utc(2026, 2, 1, 10, 1, 0)).is_empty());
    assert_eq!(
        due_flows(&flows, &latest_runs, utc(2026, 2, 2, 7, 1, 0)),
        ["daily"]
    );
}

#[tokio::test]
async fn scheduler_loop_runs_due_flows_once_per_interval() {
    let root = std::env::temp_dir().join(format!("crawl-scheduler-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("create scheduler fixture directory");
    let database = std::sync::Arc::new(
        crate::database::Database::connect(&crate::config::DatabaseConfig {
            url: format!("sqlite://{}", root.join("crawl.db").display()),
            max_connections: 4,
            ..Default::default()
        })
        .await
        .expect("open scheduler fixture database"),
    );
    let stopping = CancellationToken::new();
    let service = std::sync::Arc::new(CrawlService::new(
        std::sync::Arc::clone(&database),
        std::sync::Arc::new(crate::database::secrets::EnvSecretResolver),
        None,
        stopping.clone(),
    ));
    let scheduled = flow("scheduled-once", "0 0 1 1 *", "UTC", Some(946_684_800));
    service
        .save_flow(&scheduled.flow)
        .await
        .expect("save scheduled flow");
    service
        .set_enabled(&scheduled.flow.id, true)
        .await
        .expect("enable scheduled flow");
    sqlx::query("UPDATE crawl_flows SET enabled_at = 946684800 WHERE id = ?")
        .bind(&scheduled.flow.id)
        .execute(database.pool())
        .await
        .expect("make the yearly schedule due");

    start(Arc::clone(&service), stopping.clone());
    let first_run = wait_for_finished_run(&service, &scheduled.flow.id).await;
    let first_run = first_run.expect("scheduler loop should run the due flow");
    assert_eq!(first_run.trigger, "schedule");

    let marker = flow("tick-marker", "0 0 1 1 *", "UTC", Some(946_684_800));
    service
        .save_flow(&marker.flow)
        .await
        .expect("save tick marker flow");
    service
        .set_enabled(&marker.flow.id, true)
        .await
        .expect("enable tick marker flow");
    sqlx::query("UPDATE crawl_flows SET enabled_at = 946684800 WHERE id = ?")
        .bind(&marker.flow.id)
        .execute(database.pool())
        .await
        .expect("make the tick marker due");

    // Pause only while advancing the interval; resume before the scheduler's SQLite check.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(60)).await;
    tokio::time::resume();

    let marker_run = wait_for_finished_run(&service, &marker.flow.id).await;
    let marker_run = marker_run.expect("scheduler loop should tick after 60 seconds");
    assert_eq!(marker_run.trigger, "schedule");
    assert_eq!(service.runs(&scheduled.flow.id, 10).await.unwrap().len(), 1);
    assert_eq!(service.runs(&marker.flow.id, 10).await.unwrap().len(), 1);

    let next_marker = flow("next-tick-marker", "0 0 1 1 *", "UTC", Some(946_684_800));
    service
        .save_flow(&next_marker.flow)
        .await
        .expect("save next tick marker flow");
    service
        .set_enabled(&next_marker.flow.id, true)
        .await
        .expect("enable next tick marker flow");
    sqlx::query("UPDATE crawl_flows SET enabled_at = 946684800 WHERE id = ?")
        .bind(&next_marker.flow.id)
        .execute(database.pool())
        .await
        .expect("make the next tick marker due");

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(60)).await;
    tokio::time::resume();

    let next_marker_run = wait_for_finished_run(&service, &next_marker.flow.id).await;
    let next_marker_run = next_marker_run.expect("scheduler loop should tick a second time");
    assert_eq!(next_marker_run.trigger, "schedule");
    assert_eq!(service.runs(&scheduled.flow.id, 10).await.unwrap().len(), 1);
    assert_eq!(service.runs(&marker.flow.id, 10).await.unwrap().len(), 1);
    assert_eq!(
        service.runs(&next_marker.flow.id, 10).await.unwrap().len(),
        1
    );

    stopping.cancel();
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let _ = tokio::fs::remove_dir_all(root).await;
}

async fn wait_for_finished_run(service: &CrawlService, flow_id: &str) -> Option<CrawlRunRecord> {
    // Bounded by wall time: under a loaded full run the SQLite work outlasts any fixed yield count.
    for _ in 0..250 {
        let run = service
            .runs(flow_id, 10)
            .await
            .expect("list scheduled runs")
            .into_iter()
            .next();
        if run.as_ref().is_some_and(|run| run.status == "finished") {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}
