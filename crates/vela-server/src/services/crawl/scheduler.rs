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
#[path = "scheduler/tests.rs"]
mod tests;
