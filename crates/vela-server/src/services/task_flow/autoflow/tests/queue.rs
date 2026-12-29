use std::sync::Arc;
use std::time::{Duration, SystemTime};

use orchestrator::{TaskStatus, test_support::FakeClock};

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
    assert_eq!(task.dedupe_key, Some(attempts::dedupe_key(PATH)));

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

#[tokio::test]
async fn retryable_provider_failure_waits_out_its_retries_without_counting_an_attempt() {
    let clock = Arc::new(FakeClock::new(jiff::Timestamp::now()));
    let fx = Fx::paused_retrying(Arc::clone(&clock)).await;
    fx.add_source("trading/smc", "a", None);
    // Two tries of one call and two fast retries each, all failing on the provider.
    fx.gateway
        .push_errors(6, orchestrator::GatewayError::Provider);
    let handle = fx.start();

    // Moves both clocks in small steps until the only ingest Task reaches `want`.
    let advance_until = |want: TaskStatus| {
        let clock = Arc::clone(&clock);
        let fx = &fx;
        async move {
            for _ in 0..40 {
                clock.advance(Duration::from_secs(15));
                fx.elapse(Duration::from_secs(15)).await;
                let tasks = fx.tasks_of("wiki_ingestor").await;
                assert!(
                    tasks.len() <= 1,
                    "no second Task while the first is unfinished"
                );
                if let Some(task) = tasks.first()
                    && task.status == want
                {
                    return task.clone();
                }
            }
            panic!("the ingest Task never became {want:?}");
        }
    };

    // The first try (one call, two fast retries) leaves the Task waiting to be resumed, and the
    // loop waits on it.
    let task = advance_until(TaskStatus::Waiting).await;
    assert_eq!(task.error_code.as_deref(), Some("PROVIDER_UNAVAILABLE"));

    // The resumed try fails too, which ends the Task without blaming the source.
    let task = advance_until(TaskStatus::Failed).await;
    assert_eq!(
        task.error_code.as_deref(),
        Some("RECOVERY_ATTEMPTS_EXHAUSTED")
    );
    assert_eq!(attempts::count(&fx.flow(), PATH, true).await.unwrap(), 0);

    // Then the loop holds for the provider delay before trying the source again.
    fx.script_ingest();
    fx.elapse(Duration::from_secs(28 * 60)).await;
    fx.assert_count("wiki_ingestor", 1).await;
    fx.elapse(Duration::from_secs(3 * 60)).await;
    let tasks = fx.finished("wiki_ingestor", 2).await;
    assert_eq!(tasks[1].status, TaskStatus::Completed);
    handle.shutdown().await;
}
