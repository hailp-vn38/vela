#[path = "support/admin_auth.rs"]
mod admin_auth;

use std::{fs, sync::Arc};

use tokio::{net::TcpListener, task::JoinHandle};
use vela_server::{
    app::bootstrap_with_providers,
    config::{AppConfig, DatabaseConfig},
    database::{Database, DatabaseError},
    providers::ProviderSet,
};

fn temp_database_url(label: &str) -> String {
    let path = std::env::temp_dir().join(format!(
        "vela-{label}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&path).unwrap();
    format!("sqlite://{}", path.join("vela.db").display())
}

fn database_config(url: String) -> DatabaseConfig {
    DatabaseConfig {
        url,
        max_connections: 2,
        busy_timeout_ms: 5_000,
        migrate_on_start: true,
        devices: Default::default(),
        history: Default::default(),
    }
}

fn config_for_database(database: DatabaseConfig) -> AppConfig {
    let path = std::env::temp_dir().join(format!(
        "vela-bootstrap-{}-{}.toml",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    fs::write(
        &path,
        format!(
            r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"

[database]
url = "{}"
max_connections = {}
busy_timeout_ms = {}
migrate_on_start = {}
"#,
            database.url,
            database.max_connections,
            database.busy_timeout_ms,
            database.migrate_on_start,
        ),
    )
    .unwrap();
    let config = AppConfig::parse_and_resolve(&path).unwrap();
    fs::remove_file(path).unwrap();
    config
}

async fn serve(router: axum::Router) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), task)
}

#[tokio::test]
async fn fresh_database_migrates_then_boots_health_and_ready_routes() {
    let directory = tempfile::tempdir().unwrap();
    let server_path = directory.path().join("server/vela.db");
    let database = database_config(format!("sqlite://{}", server_path.display()));
    let router = bootstrap_with_providers(
        config_for_database(database.clone()),
        Arc::new(ProviderSet::unavailable()),
    )
    .await
    .unwrap();
    assert!(server_path.is_file());
    assert!(directory.path().join("news/news.sqlite").is_file());

    let (base, task) = serve(router).await;
    assert_eq!(
        reqwest::get(format!("{base}/health"))
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        reqwest::get(format!("{base}/ready"))
            .await
            .unwrap()
            .status(),
        200
    );
    task.abort();

    let database = Database::connect(&database).await.unwrap();
    let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(database.pool())
        .await
        .unwrap();
    let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(foreign_keys, 1);
    assert_eq!(journal_mode, "wal");
    let table_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'agents'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(table_count, 1);
    let agent_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agents")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(
        agent_count, 0,
        "migrations never provision application rows"
    );
}

#[tokio::test]
async fn startup_without_orchestrator_or_wiki_creates_no_vault() {
    let mut config = config_for_database(database_config(temp_database_url("no-wiki")));
    let vault = std::env::temp_dir().join(format!("vela-no-wiki-{}", uuid::Uuid::new_v4()));
    config.wiki.vault_dir = vault.clone();
    assert!(!config.orchestrator.enabled && !config.wiki.enabled);

    let _router = bootstrap_with_providers(config, Arc::new(ProviderSet::unavailable()))
        .await
        .unwrap();

    assert!(!vault.exists(), "an unused wiki must not create its vault");
}

#[tokio::test]
async fn startup_marks_running_wiki_answers_interrupted_before_serving_http() {
    let database = database_config(temp_database_url("wiki-conversation-recovery"));
    let db = Database::connect(&database).await.unwrap();
    sqlx::query(
        "INSERT INTO wiki_conversations (id, title, created_at_ms, updated_at_ms) VALUES ('startup-conversation', 'Startup', 1, 2)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO wiki_conversation_messages (id, conversation_id, seq, role, content, status, created_at_ms, updated_at_ms) VALUES ('startup-user', 'startup-conversation', 1, 'user', 'Question', 'done', 1, 1), ('startup-assistant', 'startup-conversation', 2, 'assistant', '', 'running', 1, 2)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    drop(db);

    let mut config = config_for_database(database);
    config.api.enabled = true;
    config.api.jwt_secret =
        vela_server::config::SecretString::new("bootstrap-signing-secret-0123456789");
    let router = bootstrap_with_providers(config, Arc::new(ProviderSet::unavailable()))
        .await
        .unwrap();
    let (base, task) = serve(router).await;
    let response = reqwest::Client::new()
        .get(format!(
            "{base}/api/admin/knowledge/conversations/startup-conversation"
        ))
        .bearer_auth(admin_auth::admin_web_token(&reqwest::Client::new(), &base).await)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let detail: serde_json::Value = response.json().await.unwrap();
    assert_eq!(detail["messages"][1]["status"], "interrupted");
    task.abort();
}

#[tokio::test]
async fn current_database_is_idempotent_when_migrations_run_again() {
    let config = database_config(temp_database_url("idempotent"));
    Database::connect(&config).await.unwrap();
    Database::connect(&config).await.unwrap();
}

#[tokio::test]
async fn pending_schema_with_migration_on_start_disabled_fails_before_boot() {
    let mut config = database_config(temp_database_url("pending"));
    config.migrate_on_start = false;
    let error = bootstrap_with_providers(
        config_for_database(config),
        Arc::new(ProviderSet::unavailable()),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        vela_server::app::BootstrapError::Database(DatabaseError::SchemaPending)
    ));
}

#[tokio::test]
async fn failed_migration_history_fails_before_boot() {
    let config = database_config(temp_database_url("failed-history"));
    let database = Database::connect(&config).await.unwrap();
    sqlx::query("UPDATE _sqlx_migrations SET success = 0 WHERE version = 1")
        .execute(database.pool())
        .await
        .unwrap();
    drop(database);

    let error = bootstrap_with_providers(
        config_for_database(config),
        Arc::new(ProviderSet::unavailable()),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        vela_server::app::BootstrapError::Database(DatabaseError::Migration)
    ));
}

#[tokio::test]
async fn schema_newer_than_binary_is_rejected_before_listener_bind() {
    let config = database_config(temp_database_url("newer"));
    let database = Database::connect(&config).await.unwrap();
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (999, 'future', 1, X'00', 0)",
    )
    .execute(database.pool())
    .await
    .unwrap();
    drop(database);

    let error = bootstrap_with_providers(
        config_for_database(config),
        Arc::new(ProviderSet::unavailable()),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        vela_server::app::BootstrapError::Database(DatabaseError::SchemaIncompatible)
    ));
}

#[tokio::test]
async fn missing_database_parent_is_created_and_existing_rows_survive_restart() {
    let root = std::env::temp_dir().join(format!("vela-parent-{}", uuid::Uuid::new_v4()));
    let path = root.join("data/nested/voice.db");
    let config = database_config(format!("sqlite://{}", path.display()));
    let database = Database::connect(&config).await.unwrap();
    assert!(path.is_file());
    sqlx::query("CREATE TABLE startup_marker (value TEXT NOT NULL)")
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO startup_marker VALUES ('preserved')")
        .execute(database.pool())
        .await
        .unwrap();
    database.pool().close().await;
    let reopened = Database::connect(&config).await.unwrap();
    let value: (String,) = sqlx::query_as("SELECT value FROM startup_marker")
        .fetch_one(reopened.pool())
        .await
        .unwrap();
    assert_eq!(value.0, "preserved");
    reopened.pool().close().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn database_parent_that_is_a_file_fails_before_boot() {
    let path = std::env::temp_dir().join(format!("vela-blocked-{}", uuid::Uuid::new_v4()));
    fs::write(&path, b"not a directory").unwrap();
    let config = database_config(format!("sqlite://{}/voice.db", path.display()));
    let error = bootstrap_with_providers(
        config_for_database(config),
        Arc::new(ProviderSet::unavailable()),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        vela_server::app::BootstrapError::Database(_)
    ));
    assert_eq!(fs::read(&path).unwrap(), b"not a directory");
    fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn upgrade_drops_the_legacy_job_tables_even_when_they_hold_rows() {
    let config = database_config(temp_database_url("legacy-jobs"));
    let options = config
        .url
        .parse::<sqlx::sqlite::SqliteConnectOptions>()
        .unwrap()
        .create_if_missing(true);
    let old = sqlx::SqlitePool::connect_with(options).await.unwrap();
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.migrations = migrator
        .iter()
        .filter(|migration| migration.version < 5)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    migrator.run(&old).await.unwrap();
    let seeded: i64 = sqlx::query_scalar("SELECT count(*) FROM core_plugin_settings")
        .fetch_one(&old)
        .await
        .unwrap();
    assert!(seeded > 0);
    old.close().await;

    let database = Database::connect(&config).await.unwrap();
    let legacy: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND (name LIKE 'job\\_%' ESCAPE '\\' \
         OR name LIKE '%plugin%' OR name IN ('knowledge_proposals', 'knowledge_draft_resolutions'))",
    )
    .fetch_all(database.pool())
    .await
    .unwrap();
    assert!(legacy.is_empty(), "{legacy:?}");
    let broken = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(database.pool())
        .await
        .unwrap();
    assert!(broken.is_empty());
}
