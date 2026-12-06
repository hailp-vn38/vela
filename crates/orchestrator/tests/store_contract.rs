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
