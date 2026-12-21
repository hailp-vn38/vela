//! A backup carries no server provider defaults: an import keeps a default only while it still
//! names an enabled provider.

use super::super::*;
use super::support::{cleanup_db_file, export_json, import, open_temp_db};

async fn insert_tts(db: &Database, enabled: bool) -> i64 {
    sqlx::query(
        "INSERT INTO providers (key,name,type,adapter,config_json,enabled,created_at,updated_at) \
         VALUES ('edge','Edge','tts','edge_tts','{}',?,1,1)",
    )
    .bind(i64::from(enabled))
    .execute(db.pool())
    .await
    .expect("provider");
    sqlx::query_scalar("SELECT id FROM providers WHERE key='edge'")
        .fetch_one(db.pool())
        .await
        .expect("provider id")
}

async fn default_count(db: &Database) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM server_provider_defaults")
        .fetch_one(db.pool())
        .await
        .expect("defaults")
}

#[tokio::test]
async fn an_import_that_disables_a_default_provider_clears_the_default() {
    let (src, src_path) = open_temp_db("defaults-src").await;
    let (dst, dst_path) = open_temp_db("defaults-dst").await;
    insert_tts(&src, false).await;
    let id = insert_tts(&dst, true).await;
    sqlx::query(
        "INSERT INTO server_provider_defaults (provider_type,provider_source,provider_id,updated_at) \
         VALUES ('tts','database',?,1)",
    )
    .bind(id)
    .execute(dst.pool())
    .await
    .expect("default");
    let payload = export_json(&src).await;

    import(&dst, &payload, ImportMode::Merge)
        .await
        .expect("import");

    assert_eq!(default_count(&dst).await, 0);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}
