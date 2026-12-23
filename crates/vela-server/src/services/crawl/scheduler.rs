use std::{collections::BTreeMap, sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use recurrence::Recurrence;
use tokio_util::sync::CancellationToken;

use crate::services::crawl::{
    CrawlRunTrigger, CrawlService, CrawlServiceError,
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
            let recurrence =
                Recurrence::parse(stored.flow.schedule.as_deref()?, &stored.flow.timezone).ok()?;
            // Whichever is later: a re-enabled flow waits for its next time instead of making up
            // for the runs it missed while disabled.
            let anchor = latest_runs
                .get(&stored.flow.id)
                .map(|run| run.queued_at)
                .max(stored.enabled_at)?;
            let next = recurrence.next_after(DateTime::from_timestamp(anchor, 0)?)?;
            (next <= now).then(|| stored.flow.id.clone())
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
                                error = %error.code(),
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
                    error = %error.code(),
                    "Scheduled crawl run could not be started"
                );
            }
        }));
    }
    Ok(workers)
}

#[cfg(test)]
#[path = "scheduler/tests.rs"]
mod tests;
