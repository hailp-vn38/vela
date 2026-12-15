//! Migration 0155 deletes the Muse rows the server stored. The fixture is written against the schema
//! as it stands at 0154, so the real migration runs on data that still holds Muse rows, and the
//! rows of other vendors must survive it.

use std::{borrow::Cow, str::FromStr};

use sqlx::{
    SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use super::{
    MIGRATOR,
    llm_gateway_migration::{MigrationSources, drop_orphaned_aliases, migrate},
};

/// The newest migration before the Muse removal.
const BEFORE_MUSE_REMOVAL: i64 = 154;

/// Muse rows next to Gemini rows, in every table that names a provider, a gateway model or a
/// gateway account. Every foreign key holds, so the fixture is a state the server can reach. The
/// alias rows differ by schema and are added separately.
const MUSE_ROWS: &str = r#"
INSERT INTO llm_gateway_accounts (account_key, vendor, label, credential_json, created_at, updated_at) VALUES
    ('muse_main', 'muse', 'Muse', '{}', 1, 1),
    ('gemini_main', 'gemini', 'Gemini', '{}', 1, 1);

INSERT INTO llm_gateway_models (model_ref, vendor, model, display_name, enabled, tags_json, created_at, updated_at) VALUES
    ('mu/muse-all', 'muse', 'muse-all', 'Muse All', 1, '["chat"]', 1, 1),
    ('gm/gemini-3.8-flash-tiered', 'gemini', 'gemini-3.8-flash-tiered', 'Gemini Flash', 1, '["chat"]', 1, 1);

INSERT INTO providers (id, key, name, type, adapter, config_json, enabled, revision, created_at, updated_at) VALUES
    (1, 'muse_pool', 'Muse pool', 'llm', 'llm_gateway', '{"gateway_binding":"pool:muse","model":"muse-all"}', 1, 1, 1, 1),
    (2, 'muse_account', 'Muse account', 'llm', 'llm_gateway', '{"gateway_binding":"account:muse_main","model":"muse-all"}', 1, 1, 1, 1),
    (3, 'muse_legacy', 'Muse legacy', 'llm', 'muse', '{"model":"muse-all"}', 1, 1, 1, 1),
    (4, 'gemini_pool', 'Gemini pool', 'llm', 'llm_gateway', '{"gateway_binding":"pool:gemini","model":"gemini-3.8-flash-tiered"}', 1, 1, 1, 1),
    (5, 'gemini_account', 'Gemini account', 'llm', 'llm_gateway', '{"gateway_binding":"account:gemini_main","model":"gemini-3.8-flash-tiered"}', 1, 1, 1, 1);

INSERT INTO agent_templates (id, key, name, language, prompt, created_at, updated_at) VALUES
    (1, 'muse_pool_binding', 'Muse pool', 'vi', 'prompt', 1, 1),
    (2, 'muse_account_binding', 'Muse account', 'vi', 'prompt', 1, 1),
    (3, 'muse_model_binding', 'Muse model', 'vi', 'prompt', 1, 1),
    (4, 'gemini_pool_binding', 'Gemini pool', 'vi', 'prompt', 1, 1),
    (5, 'gemini_model_binding', 'Gemini model', 'vi', 'prompt', 1, 1);

INSERT INTO template_provider_bindings (template_id, provider_type, provider_source, provider_id, config_provider_key, created_at, updated_at) VALUES
    (1, 'llm', 'database', 1, NULL, 1, 1),
    (2, 'llm', 'database', 2, NULL, 1, 1),
    (3, 'llm', 'gateway', NULL, 'mu/muse-all', 1, 1),
    (4, 'llm', 'database', 4, NULL, 1, 1),
    (5, 'llm', 'gateway', NULL, 'gm/gemini-3.8-flash-tiered', 1, 1);

INSERT INTO speakers (id, key, name, created_at, updated_at) VALUES (1, 'alice', 'Alice', 1, 1);

INSERT INTO speaker_voiceprints (speaker_id, embedding_space, provider_id, provider_key, dims, vector, sample_count, browser_validation_status, enrolled_at, updated_at) VALUES
    (1, 'space-muse', 1, 'muse_pool', 2, X'0000', 1, 'passed', 1, 1),
    (1, 'space-builtin', NULL, 'builtin', 2, X'0000', 1, 'passed', 1, 1);

INSERT INTO speaker_enrollment_drafts (id, speaker_id, embedding_space, provider_id, provider_key, provider_revision, runtime_id, sample_rate, status, base_speaker_revision, created_at, expires_at) VALUES
    ('draft-muse', 1, 'space-muse', 1, 'muse_pool', 1, 'runtime', 16000, 'collecting', 1, 1, 100);
"#;

/// The aliases before the retire rebuild: `provider_id` is still a column, and `model_ref` may be
/// unset. An alias bound to a Muse provider can only be found through `provider_id`.
const PRE_RETIRE_ALIASES: &str = r#"
INSERT INTO inference_api_aliases (alias, provider_id, model_ref, created_at) VALUES
    ('muse-account', 2, NULL, 1),
    ('muse-model', NULL, 'mu/muse-all', 1),
    ('gemini-pool', 4, NULL, 1),
    ('gemini-model', NULL, 'gm/gemini-3.8-flash-tiered', 1);
"#;

/// The aliases after the retire rebuild: every alias names a model ref, and none has `provider_id`.
const POST_RETIRE_ALIASES: &str = r#"
INSERT INTO inference_api_aliases (alias, model_ref, created_at) VALUES
    ('muse-model', 'mu/muse-all', 1),
    ('gemini-model', 'gm/gemini-3.8-flash-tiered', 1);
"#;

/// The migrator with only the migrations up to `version`, as the server had them before 0155.
fn migrator_up_to(version: i64) -> Migrator {
    Migrator {
        migrations: Cow::Owned(
            MIGRATOR
                .migrations
                .iter()
                .filter(|migration| migration.version <= version)
                .cloned()
                .collect(),
        ),
        ignore_missing: MIGRATOR.ignore_missing,
        locking: MIGRATOR.locking,
        no_tx: MIGRATOR.no_tx,
    }
}

/// A connection the way the startup migration runs: foreign keys are off.
async fn migration_pool() -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::from_str("sqlite::memory:")
                .expect("sqlite url")
                .foreign_keys(false),
        )
        .await
        .expect("in-memory database")
}

/// A migration connection with the migrations before 0155 applied.
async fn pool_before_muse_removal() -> SqlitePool {
    let pool = migration_pool().await;
    migrator_up_to(BEFORE_MUSE_REMOVAL)
        .run(&pool)
        .await
        .expect("migrations before 0155");
    pool
}

async fn texts(pool: &SqlitePool, sql: &str) -> Vec<String> {
    sqlx::query_scalar(sql)
        .fetch_all(pool)
        .await
        .expect("text query")
}

async fn ints(pool: &SqlitePool, sql: &str) -> Vec<i64> {
    sqlx::query_scalar(sql)
        .fetch_all(pool)
        .await
        .expect("integer query")
}

async fn count(pool: &SqlitePool, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool)
        .await
        .expect("count query")
}

/// The Muse rows that 0155 deletes or clears, checked on either schema of the alias table. The
/// rows of other vendors must still be there.
async fn assert_muse_rows_removed(pool: &SqlitePool) {
    assert_eq!(
        texts(pool, "SELECT key FROM providers ORDER BY key").await,
        ["gemini_account", "gemini_pool"]
    );
    assert_eq!(
        texts(
            pool,
            "SELECT account_key FROM llm_gateway_accounts ORDER BY account_key"
        )
        .await,
        ["gemini_main"]
    );
    assert_eq!(
        texts(
            pool,
            "SELECT model_ref FROM llm_gateway_models ORDER BY model_ref"
        )
        .await,
        ["gm/gemini-3.8-flash-tiered"]
    );
    assert_eq!(
        ints(
            pool,
            "SELECT template_id FROM template_provider_bindings ORDER BY template_id"
        )
        .await,
        [4, 5]
    );
    assert_eq!(
        texts(
            pool,
            "SELECT embedding_space FROM speaker_voiceprints ORDER BY embedding_space"
        )
        .await,
        ["space-builtin"]
    );
    assert_eq!(
        count(
            pool,
            "SELECT COUNT(*) FROM speaker_enrollment_drafts WHERE id = 'draft-muse' AND provider_id IS NULL",
        )
        .await,
        1
    );
    assert_eq!(
        count(pool, "SELECT COUNT(*) FROM pragma_foreign_key_check").await,
        0
    );
}

#[tokio::test]
async fn remove_muse_migration_deletes_muse_rows_only() {
    let pool = pool_before_muse_removal().await;
    sqlx::raw_sql(MUSE_ROWS)
        .execute(&pool)
        .await
        .expect("muse fixture");
    sqlx::raw_sql(PRE_RETIRE_ALIASES)
        .execute(&pool)
        .await
        .expect("pre-retire aliases");

    MIGRATOR.run(&pool).await.expect("migrations through 0155");
    // Startup runs the gateway migration after the migrator, and its first step drops the alias
    // that 0155 left naming a deleted Muse provider.
    drop_orphaned_aliases(&pool)
        .await
        .expect("orphaned aliases");

    assert_muse_rows_removed(&pool).await;
    assert_eq!(
        texts(
            &pool,
            "SELECT alias FROM inference_api_aliases ORDER BY alias"
        )
        .await,
        ["gemini-model", "gemini-pool"]
    );
}

#[tokio::test]
async fn remove_muse_migration_runs_on_the_schema_after_retire() {
    let pool = pool_before_muse_removal().await;
    // The gateway migration that runs at startup rebuilds the alias table without `provider_id`.
    // The table is empty here, so the rebuild gives the schema the real database holds.
    let store = tempfile::tempdir().expect("temp dir");
    migrate(
        &pool,
        &MigrationSources {
            store_dir: store.path(),
            news_db: None,
        },
    )
    .await
    .expect("gateway migration");
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM pragma_table_info('inference_api_aliases') WHERE name = 'provider_id'",
        )
        .await,
        0
    );
    sqlx::raw_sql(MUSE_ROWS)
        .execute(&pool)
        .await
        .expect("muse fixture");
    sqlx::raw_sql(POST_RETIRE_ALIASES)
        .execute(&pool)
        .await
        .expect("post-retire aliases");

    MIGRATOR.run(&pool).await.expect("migrations through 0155");

    assert_muse_rows_removed(&pool).await;
    assert_eq!(
        texts(
            &pool,
            "SELECT alias FROM inference_api_aliases ORDER BY alias"
        )
        .await,
        ["gemini-model"]
    );
}
