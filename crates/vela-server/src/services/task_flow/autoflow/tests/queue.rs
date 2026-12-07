use std::time::{Duration, SystemTime};

use orchestrator::TaskStatus;

use super::{Fx, text};
use crate::services::task_flow::autoflow::{MAX_SOURCE_ATTEMPTS, attempts, ingest_request, plan};

const PATH: &str = "sources/trading/smc/a.md";

async fn quarantined_fixture() -> (Fx, super::AutoFlowHandle) {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    for _ in 0..MAX_SOURCE_ATTEMPTS {
        fx.script_failure("WIKI_TEST_FAILURE");
    }
    let handle = fx.start();
    fx.finished("wiki_ingestor", MAX_SOURCE_ATTEMPTS).await;
    (fx, handle)
}

#[tokio::test]
async fn completed_but_still_pending_counts_attempt() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    fx.gateway.push_response(text("done, but wrote nothing"));
    let task = fx
        .orchestrator
        .tasks()
        .create(ingest_request(PATH, None, &[]))
        .await
        .unwrap();
    fx.finished("wiki_ingestor", 1).await;
    assert_eq!(
        task.dedupe_key.as_deref(),
        Some("ingest:sources/trading/smc/a.md")
    );

    let flow = fx.flow();
    assert_eq!(attempts::count(&flow, PATH, true).await.unwrap(), 1);
    // Once the source is no longer pending, the same Task is not a failed attempt.
    assert_eq!(attempts::count(&flow, PATH, false).await.unwrap(), 0);
}

#[tokio::test]
async fn provider_failure_does_not_count_attempt() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    fx.gateway
        .push_error(orchestrator::GatewayError::NotConfigured);
    let handle = fx.start();
    let tasks = fx.finished("wiki_ingestor", 1).await;

    assert_eq!(tasks[0].status, TaskStatus::Failed);
    assert_eq!(tasks[0].error_code.as_deref(), Some("MODEL_NOT_CONFIGURED"));
    assert_eq!(attempts::count(&fx.flow(), PATH, true).await.unwrap(), 0);
    handle.shutdown().await;
}

#[tokio::test]
async fn three_failures_quarantine_source() {
    let (fx, handle) = quarantined_fixture().await;
    fx.assert_no_more(
        "wiki_ingestor",
        MAX_SOURCE_ATTEMPTS,
        Duration::from_millis(400),
    )
    .await;
    assert_eq!(handle.quarantined_sources().await.unwrap(), [PATH]);
    handle.shutdown().await;
}

#[tokio::test]
async fn deferred_source_is_not_listed_as_quarantined() {
    let (fx, handle) = quarantined_fixture().await;
    fx.ledger.defer_for_video("vid-1").await.unwrap();
    fx.ledger
        .record_deferred_source_path("vid-1", PATH)
        .await
        .unwrap();

    assert!(handle.quarantined_sources().await.unwrap().is_empty());
    handle.shutdown().await;
}

#[tokio::test]
async fn saved_path_is_forgotten_once_not_pending() {
    let fx = Fx::new().await;
    let path = fx.add_source("trading/smc", "a", None);
    fx.shared.source_saved(&path);
    fx.summarize(&path);

    let _ = plan::next_step(&fx.flow(), None).await.unwrap();
    assert!(fx.shared.settle().tool_saved.is_empty());
}

#[tokio::test]
async fn editing_source_releases_quarantine() {
    let (fx, handle) = quarantined_fixture().await;
    fx.script_ingest();
    let file = std::fs::File::options()
        .write(true)
        .open(fx.vault.join(PATH))
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3600))
        .unwrap();

    assert!(handle.quarantined_sources().await.unwrap().is_empty());
    fx.notify.notify_one();
    fx.finished("wiki_ingestor", MAX_SOURCE_ATTEMPTS + 1).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn admin_release_clears_quarantine() {
    let (fx, handle) = quarantined_fixture().await;
    assert!(
        !handle
            .release("sources/trading/smc/missing.md")
            .await
            .unwrap()
    );
    fx.script_ingest();

    assert!(handle.release(PATH).await.unwrap());
    assert!(handle.quarantined_sources().await.unwrap().is_empty());
    let tasks = fx.finished("wiki_ingestor", MAX_SOURCE_ATTEMPTS + 1).await;
    assert_eq!(tasks.last().unwrap().status, TaskStatus::Completed);
    handle.shutdown().await;
}

#[tokio::test]
async fn deferred_video_is_skipped() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "parked-video", Some("vid-1"));
    fx.add_source("trading/smc", "parked-path", None);
    let wanted = fx.add_source("trading/smc", "wanted", None);
    fx.ledger.defer_for_video("vid-1").await.unwrap();
    fx.ledger.defer_for_video("vid-2").await.unwrap();
    fx.ledger
        .record_deferred_source_path("vid-2", "sources/trading/smc/parked-path.md")
        .await
        .unwrap();
    fx.script_ingest();
    let handle = fx.start();

    let tasks = fx.finished("wiki_ingestor", 1).await;
    assert_eq!(tasks[0].references, [wanted]);
    fx.assert_no_more("wiki_ingestor", 1, Duration::from_millis(400))
        .await;
    handle.shutdown().await;
}
