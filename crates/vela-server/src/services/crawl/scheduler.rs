use std::{collections::BTreeMap, sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use tokio_util::sync::CancellationToken;

use crate::services::crawl::{
    CrawlRunTrigger, CrawlService, CrawlServiceError, parse_cron_schedule,
    store::{CrawlRunRecord, StoredCrawlFlow},
};

fn due_flows(
    flows: &[StoredCrawlFlow],
    latest_runs: &BTreeMap<String, CrawlRunRecord>,
    now: DateTime<Utc>,
) -> Vec<String> {
    flows
        .iter()
        .filter_map(|stored| {
            if !stored.enabled {
                return None;
            }
            let schedule = parse_cron_schedule(stored.flow.schedule.as_deref()?).ok()?;
            let timezone = stored.flow.timezone.parse::<Tz>().ok()?;
            let anchor = latest_runs
                .get(&stored.flow.id)
                .map(|run| run.queued_at)
                .or(stored.enabled_at)?;
            let anchor = DateTime::from_timestamp(anchor, 0)?.with_timezone(&timezone);
            let next = schedule.after(&anchor).next()?;
            (next <= now.with_timezone(&timezone)).then(|| stored.flow.id.clone())
        })
        .collect()
}

pub fn start(service: Arc<CrawlService>, stopping: CancellationToken) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = stopping.cancelled() => break,
                _ = interval.tick() => {
                    match check_due(&service, Utc::now()).await {
                        Ok(_workers) => {}
                        Err(error) => {
                            tracing::warn!(
                                event = "crawl_scheduler_check_failed",
                                error = %scheduler_error_code(&error),
                                "Crawl scheduler could not check due flows"
                            );
                        }
                    }
                }
            }
        }
    });
}

async fn check_due(
    service: &Arc<CrawlService>,
    now: DateTime<Utc>,
) -> Result<Vec<tokio::task::JoinHandle<()>>, CrawlServiceError> {
    let flows = service.list_flows().await?;
    let latest_runs = service.latest_runs().await?;
    let mut workers = Vec::new();
    for flow_id in due_flows(&flows, &latest_runs, now) {
        let service = Arc::clone(service);
        workers.push(tokio::spawn(async move {
            if let Err(error) = service.run(&flow_id, CrawlRunTrigger::Schedule).await
                && error != CrawlServiceError::ActiveRun
            {
                tracing::warn!(
                    event = "crawl_scheduled_run_failed",
                    error = %scheduler_error_code(&error),
                    "Scheduled crawl run could not be started"
                );
            }
        }));
    }
    Ok(workers)
}

fn scheduler_error_code(error: &CrawlServiceError) -> &'static str {
    match error {
        CrawlServiceError::NotFound => "not_found",
        CrawlServiceError::Disabled => "disabled",
        CrawlServiceError::ActiveRun => "active_run",
        CrawlServiceError::Conflict => "conflict",
        CrawlServiceError::InvalidFlow => "invalid_flow",
        CrawlServiceError::InvalidCookieImport => "invalid_cookie_import",
        CrawlServiceError::CookieImportTooLarge => "cookie_import_too_large",
        CrawlServiceError::Storage => "storage",
        CrawlServiceError::Unavailable => "unavailable",
    }
}

#[cfg(test)]
mod tests {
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

    #[tokio::test]
    async fn scheduled_flow_runs_once_when_rechecked_after_pause() {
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
        let flow = CrawlFlow::from_json(
            &serde_json::json!({
                "id": "scheduled-once",
                "title": "Scheduled flow",
                "allowed_hosts": ["example.com"],
                "schedule": "0 0 1 1 *",
                "timezone": "UTC",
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
        .expect("valid scheduled flow");
        service.save_flow(&flow).await.expect("save scheduled flow");
        service
            .set_enabled(&flow.id, true)
            .await
            .expect("enable scheduled flow");
        sqlx::query("UPDATE crawl_flows SET enabled_at = 946684800 WHERE id = ?")
            .bind(&flow.id)
            .execute(database.pool())
            .await
            .expect("make the yearly schedule due");

        let first_now = Utc::now();
        let stored_flows = service.list_flows().await.expect("list enabled flows");
        let latest_runs = service.latest_runs().await.expect("list latest runs");
        assert_eq!(
            due_flows(&stored_flows, &latest_runs, first_now),
            [flow.id.as_str()]
        );

        let first_workers = check_due(&service, first_now)
            .await
            .expect("check due scheduled flows");
        assert_eq!(first_workers.len(), 1);
        for worker in first_workers {
            worker.await.expect("scheduled run task should finish");
        }
        let first_run = service
            .runs(&flow.id, 10)
            .await
            .expect("list scheduled runs")
            .into_iter()
            .next()
            .expect("scheduled flow should have a run");
        assert_ne!(first_run.status, "queued");
        assert_eq!(first_run.trigger, "schedule");

        let latest_runs = service.latest_runs().await.expect("list latest runs");
        // Advance the scheduler clock after SQLite work, then resume it for the next direct tick.
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(60)).await;
        tokio::time::resume();
        let next_now = first_now + chrono::Duration::seconds(60);
        let next_workers = check_due(&service, next_now)
            .await
            .expect("check next scheduled tick");
        assert!(next_workers.is_empty());
        assert!(due_flows(&stored_flows, &latest_runs, next_now).is_empty());

        stopping.cancel();
        let _ = tokio::fs::remove_dir_all(root).await;
    }
}
