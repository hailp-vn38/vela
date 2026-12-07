use super::ledger::{CollectionLedger, ITEM_FAILED, ITEM_SAVED};
use crate::{config::DatabaseConfig, database::Database};

async fn open(dir: &std::path::Path) -> Database {
    let config = DatabaseConfig {
        url: format!("sqlite://{}", dir.join("voice-agent.db").display()),
        ..DatabaseConfig::default()
    };
    Database::connect(&config).await.unwrap()
}

#[tokio::test]
async fn deferred_selection_survives_reopen_and_can_resume_by_path_or_video() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path()).await;
    let ledger = CollectionLedger::new(db.pool().clone());
    let path = "sources/topic/video-one.md";
    ledger
        .record_deferred_source_path("undeferred", path)
        .await
        .unwrap();
    ledger.defer_for_video("video-two").await.unwrap();
    ledger.defer_for_video("video-one").await.unwrap();
    ledger
        .record_deferred_source_path("video-one", path)
        .await
        .unwrap();
    ledger.defer_for_video("video-one").await.unwrap();
    db.pool().close().await;

    let reopened = open(dir.path()).await;
    let ledger = CollectionLedger::new(reopened.pool().clone());
    assert_eq!(
        ledger.deferred_video_ids().await.unwrap(),
        ["video-one", "video-two"]
    );
    assert_eq!(ledger.deferred_paths().await.unwrap(), [path]);
    ledger.resume_for_source_path(path).await.unwrap();
    assert_eq!(ledger.deferred_video_ids().await.unwrap(), ["video-two"]);
    assert!(ledger.deferred_paths().await.unwrap().is_empty());
    ledger.resume_for_video("video-two").await.unwrap();
    assert!(ledger.deferred_video_ids().await.unwrap().is_empty());
}

#[tokio::test]
async fn collection_records_outcomes_across_playlists_and_preserves_attempts_on_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path()).await;
    let ledger = CollectionLedger::new(db.pool().clone());
    assert_eq!(
        ledger.collection_item_identity("video").await.unwrap(),
        None
    );
    let entry = ("video".to_string(), "Original".to_string());
    let other = ("other".to_string(), "Other".to_string());
    ledger
        .upsert_collection_items("first", std::slice::from_ref(&entry))
        .await
        .unwrap();
    ledger
        .upsert_collection_items("second", &[other.clone(), entry])
        .await
        .unwrap();
    ledger
        .record_collection_outcome("video", ITEM_FAILED, None, Some("fetch failed"))
        .await
        .unwrap();
    ledger
        .upsert_collection_items("second", &[("video".into(), "New title".into()), other])
        .await
        .unwrap();

    let first = ledger.list_collection_items("first").await.unwrap();
    let second = ledger.list_collection_items("second").await.unwrap();
    assert_eq!(first[0].last_error.as_deref(), Some("fetch failed"));
    assert_eq!(second[0].item_id, "video");
    assert_eq!(second[0].status, ITEM_FAILED);
    assert_eq!(second[0].attempts, 1);
    assert_eq!(second[0].position, 1);
    assert_eq!(second[0].title, "New title");

    ledger
        .record_collection_outcome("video", ITEM_SAVED, Some("topic/video.md"), None)
        .await
        .unwrap();
    let saved = &ledger.list_collection_items("second").await.unwrap()[0];
    assert_eq!(saved.status, ITEM_SAVED);
    assert_eq!(saved.attempts, 1);
    assert!(saved.last_error.is_none());
    assert!(
        ledger
            .collection_item_identity("video")
            .await
            .unwrap()
            .is_some()
    );
}
