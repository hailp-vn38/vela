use std::time::Duration;

use orchestrator::TaskStatus;

use super::{Fx, text};

fn page(title: &str) -> String {
    format!("---\ntitle: {title}\ncategory: entity\n---\n\nBody.\n")
}

#[tokio::test]
async fn synthesis_runs_only_when_queue_empty() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    fx.add_source("trading/smc", "b", None);
    fx.script_ingest();
    fx.script_ingest();
    let handle = fx.start();

    let ingests = fx.finished("wiki_ingestor", 2).await;
    let curators = fx.finished("wiki_curator", 1).await;
    let last_ingest_end = ingests
        .iter()
        .map(|t| t.finished_at.unwrap())
        .max()
        .unwrap();
    assert!(curators[0].created_at >= last_ingest_end);
    assert_eq!(
        curators[0].dedupe_key.as_deref(),
        Some(crate::services::task_flow::autoflow::attempts::SYNTHESIS_DEDUPE_KEY)
    );
    assert!(curators[0].instructions.contains("trading/smc"));
    handle.shutdown().await;
}

#[tokio::test]
async fn unchanged_vault_signature_skips_synthesis() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    let handle = fx.start();
    fx.finished("wiki_curator", 1).await;

    fx.notify.notify_one();
    fx.assert_no_more("wiki_curator", 1, Duration::from_millis(400))
        .await;
    handle.shutdown().await;
}

#[tokio::test]
async fn failed_synthesis_waits_for_vault_change() {
    let fx = Fx::new().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    fx.script_failure("WIKI_TEST_FAILURE");
    let handle = fx.start();
    let first = fx.finished("wiki_curator", 1).await;
    assert_eq!(first[0].status, TaskStatus::Failed);

    fx.notify.notify_one();
    fx.assert_no_more("wiki_curator", 1, Duration::from_millis(400))
        .await;
    // No attempt counting, no quarantine for synthesis.
    assert!(handle.quarantined_sources().await.unwrap().is_empty());

    fx.wiki
        .files()
        .write("wiki/entities/x.md", &page("X"), None)
        .unwrap();
    fx.gateway.push_response(text("synthesised"));
    fx.notify.notify_one();
    fx.finished("wiki_curator", 2).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn synthesis_provider_failure_retries_after_delay() {
    let fx = Fx::paused().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    fx.gateway
        .push_error(orchestrator::GatewayError::NotConfigured);
    let handle = fx.start();
    let first = fx.finished("wiki_curator", 1).await;
    assert_eq!(first[0].error_code.as_deref(), Some("MODEL_NOT_CONFIGURED"));

    fx.elapse(Duration::from_secs(29 * 60)).await;
    fx.assert_count("wiki_curator", 1).await;
    fx.gateway.push_response(text("synthesised"));
    fx.finished("wiki_curator", 2).await;
    handle.shutdown().await;
}
