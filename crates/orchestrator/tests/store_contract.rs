#![cfg(feature = "test-support")]
use orchestrator::{ErrorCode, test_support::StoreProbe};

#[tokio::test]
async fn second_owner_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let first = StoreProbe::open(dir.path()).await.unwrap();
    let error = match StoreProbe::open(dir.path()).await {
        Ok(_) => panic!("second owner unexpectedly acquired lock"),
        Err(error) => error,
    };
    assert_eq!(error.code(), ErrorCode::StoreAlreadyOwned);
    drop(first);
    assert!(StoreProbe::open(dir.path()).await.is_ok());
}

#[tokio::test]
async fn fresh_store_applies_single_migration() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreProbe::open(dir.path()).await.unwrap();
    assert_eq!(store.migration_count().await.unwrap(), 1);
}

#[tokio::test]
async fn slow_subscriber_requires_resync() {
    use orchestrator::{FeedItem, test_support::FeedProbe};
    let feed = FeedProbe::new(1);
    let mut subscription = feed.subscribe("root");
    feed.publish("root");
    feed.publish("root");
    assert!(matches!(
        subscription.recv().await,
        Some(FeedItem::ResyncRequired)
    ));
    assert!(subscription.recv().await.is_none());
}

#[tokio::test]
async fn feed_filters_families_and_redacts_secrets() {
    use orchestrator::{FeedItem, test_support::FeedProbe};
    let feed = FeedProbe::with_secrets(8, vec!["secret-token-123".into()]);
    let mut subscription = feed.subscribe("root");
    feed.publish("other");
    feed.publish_payload("root", serde_json::json!({"text": "secret-token-123"}));
    let Some(FeedItem::Event(event)) = subscription.recv().await else {
        panic!("missing event")
    };
    assert_eq!(event.root_session_id, "root");
    assert!(!event.payload.to_string().contains("secret-token-123"));
}

#[tokio::test]
async fn closing_the_feed_drains_queued_events_then_ends() {
    use orchestrator::{FeedItem, test_support::FeedProbe};
    let feed = FeedProbe::new(8);
    let mut subscription = feed.subscribe("root");
    feed.publish("root");
    feed.close();
    assert!(matches!(
        subscription.recv().await,
        Some(FeedItem::Event(_))
    ));
    assert!(subscription.recv().await.is_none());
}

#[test]
fn delta_filter_redacts_secret_split_across_fragments() {
    use orchestrator::test_support::{DeltaProbe, FeedProbe};
    let feed = FeedProbe::with_secrets(8, vec!["sk-secret-value-123".into()]);
    let mut filter = DeltaProbe::from_feed(&feed);
    let mut output = String::new();
    for fragment in ["key is sk-sec", "ret-val", "ue-123 ok ", "bye"] {
        output.push_str(&filter.push(fragment));
    }
    output.push_str(&filter.flush());
    assert_eq!(output, "key is [redacted] ok bye");
}

#[tokio::test]
async fn migration_runs_from_empty_db_and_is_rerunnable() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreProbe::open(dir.path()).await.unwrap();
    assert_eq!(store.migration_count().await.unwrap(), 1);
    drop(store);
    let reopened = StoreProbe::open(dir.path()).await.unwrap();
    assert_eq!(reopened.migration_count().await.unwrap(), 1);
}

#[tokio::test]
async fn events_publish_after_commit() {
    use orchestrator::{FeedItem, test_support::EmitterProbe};
    let dir = tempfile::tempdir().unwrap();
    let probe = EmitterProbe::open(dir.path()).await.unwrap();
    let mut rolled_back = probe.subscribe("rolled-back");
    probe.insert_session_and_publish("rolled-back", false).await;
    let mut committed = probe.subscribe("committed");
    probe.insert_session_and_publish("committed", true).await;
    assert!(matches!(committed.recv().await, Some(FeedItem::Event(_))));
    probe.close();
    assert!(
        rolled_back.recv().await.is_none(),
        "rollback must not publish"
    );
}
