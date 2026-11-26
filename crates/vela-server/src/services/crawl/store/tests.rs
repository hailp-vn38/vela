use super::*;

use crate::{config::DatabaseConfig, database::Database, services::crawl::flow::CrawlFlow};
use std::str::FromStr;

const USER_FLOW: &str = r#"
id = "example-forum"
title = "Example forum"
allowed_hosts = ["forum.example.com"]

[auth]
kind = "none"

[crawl]
seeds = ["https://forum.example.com/news"]
scope = { same_host = true }
render = "never"
"#;

async fn open_database() -> (Database, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("crawl-flow-{}.db", uuid::Uuid::new_v4()));
    let database = Database::connect(&DatabaseConfig {
        url: format!("sqlite://{}", path.display()),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("database migrations run");
    (database, path)
}

#[tokio::test]
async fn repository_lists_builtins_rejects_collisions_and_persists_enabled_state() {
    let (database, path) = open_database().await;
    let repository = CrawlFlowRepository::new(&database);

    let flows = repository.list().await.expect("list flows");
    let builtin = flows
        .iter()
        .find(|flow| flow.flow.id == "rust-lang-home")
        .expect("embedded builtin is listed");
    assert_eq!(builtin.origin, FlowOrigin::Builtin);
    assert!(!builtin.enabled);

    let mut duplicate = CrawlFlow::from_toml(USER_FLOW).unwrap();
    duplicate.id = "rust-lang-home".into();
    assert!(matches!(
        repository.upsert_user(&duplicate).await,
        Err(CrawlFlowRepositoryError::BuiltinIdCollision)
    ));

    repository
        .set_enabled("rust-lang-home", true)
        .await
        .expect("enable builtin");
    let enabled = repository
        .get("rust-lang-home")
        .await
        .expect("get flow")
        .expect("builtin exists");
    assert!(enabled.enabled);
    assert!(enabled.enabled_at.is_some());
    assert_eq!(enabled.origin, FlowOrigin::Builtin);

    drop(repository);
    drop(database);
    let reopened = Database::connect(&DatabaseConfig {
        url: format!("sqlite://{}", path.display()),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("existing database opens with migrations applied");
    let enabled_after_restart = CrawlFlowRepository::new(&reopened)
        .get("rust-lang-home")
        .await
        .unwrap()
        .unwrap();
    assert!(enabled_after_restart.enabled);
    assert!(enabled_after_restart.enabled_at.is_some());
    drop(reopened);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn repository_upserts_and_deletes_user_flows_without_deleting_builtins() {
    let (database, path) = open_database().await;
    let repository = CrawlFlowRepository::new(&database);
    let flow = CrawlFlow::from_toml(USER_FLOW).expect("valid user flow");

    repository
        .upsert_user(&flow)
        .await
        .expect("insert user flow");
    repository
        .set_enabled(&flow.id, true)
        .await
        .expect("enable user flow");
    let stored = repository.get(&flow.id).await.unwrap().unwrap();
    assert_eq!(stored.origin, FlowOrigin::User);
    assert!(stored.enabled);

    repository
        .delete_user(&flow.id)
        .await
        .expect("delete user flow");
    assert!(repository.get(&flow.id).await.unwrap().is_none());
    assert!(matches!(
        repository.delete_user("rust-lang-home").await,
        Err(CrawlFlowRepositoryError::BuiltinImmutable)
    ));

    drop(repository);
    drop(database);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn migration_0147_applies_to_a_database_at_version_0146() {
    let path = std::env::temp_dir().join(format!("crawl-flow-0146-{}.db", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.display());
    let options = sqlx::sqlite::SqliteConnectOptions::from_str(&url)
        .unwrap()
        .create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("open existing database file");
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.migrations = std::borrow::Cow::Owned(
        migrator
            .iter()
            .filter(|migration| migration.version < 147)
            .cloned()
            .collect(),
    );
    migrator
        .run(&pool)
        .await
        .expect("apply migrations through 0146");
    drop(pool);

    let database = Database::connect(&DatabaseConfig {
        url,
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("apply new crawl migration to existing database");
    let table_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN \
         ('crawl_flows', 'crawl_sessions', 'crawl_pages', 'crawl_runs')",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(table_count, 4);

    drop(database);
    let _ = std::fs::remove_file(path);
}
