use super::*;
use crate::config::DatabaseConfig;
use ::llm_gateway::{GatewayModelSettings, GatewayModels};

async fn test_database() -> Database {
    Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .unwrap()
}

async fn create_row(database: &Database, model: &str, enabled: bool) {
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings {
            enabled,
            ..GatewayModelSettings::new(ModelRef::parse(model).unwrap(), model.to_owned())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn every_gateway_row_is_catalogued_with_its_switch() {
    let database = test_database().await;
    create_row(&database, "cc/claude-on", true).await;
    create_row(&database, "cx/codex-off", false).await;

    let (catalog, _) = gateway_catalog(&database).await.unwrap();

    let entries = catalog
        .iter()
        .map(|(provider, enabled)| (provider.public_key(), *enabled))
        .collect::<Vec<_>>();
    assert_eq!(
        entries,
        vec![
            ("gateway:cc/claude-on".to_owned(), true),
            ("gateway:cx/codex-off".to_owned(), false),
        ]
    );
}

#[tokio::test]
async fn a_row_named_by_a_server_default_or_background_setting_is_active() {
    let database = test_database().await;
    create_row(&database, "cc/default-model", true).await;
    create_row(&database, "cx/background-model", true).await;
    create_row(&database, "gm/idle-model", true).await;
    sqlx::query(
        "INSERT INTO server_provider_defaults \
         (provider_type, provider_source, provider_id, gateway_model_ref, updated_at) \
         VALUES ('llm', 'gateway', NULL, 'cc/default-model@account', 0)",
    )
    .execute(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE background_settings SET enabled = 1, \
         orchestrator_llm_provider = 'gateway:cx/background-model' WHERE singleton = 1",
    )
    .execute(database.pool())
    .await
    .unwrap();

    let (_, active) = gateway_catalog(&database).await.unwrap();

    assert!(active.contains("gateway:cc/default-model"));
    assert!(active.contains("gateway:cx/background-model"));
    assert!(!active.contains("gateway:gm/idle-model"));
}

#[tokio::test]
async fn a_row_bound_by_an_enabled_template_is_active() {
    let database = test_database().await;
    create_row(&database, "cc/template-model", true).await;
    create_row(&database, "cx/unbound-model", true).await;
    let pool = database.pool();
    sqlx::query(
        "INSERT INTO agent_templates (key, name, language, prompt, created_at, updated_at) \
         VALUES ('gateway-test', 'Gateway test', 'en', 'prompt', 0, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agents (key, name, enabled, created_at, updated_at) \
         VALUES ('gateway-test-agent', 'Gateway test agent', 1, 0, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO agent_template_assignments (agent_id, template_id, enabled, created_at) \
         SELECT a.id, t.id, 1, 0 FROM agents a, agent_templates t \
         WHERE a.key = 'gateway-test-agent' AND t.key = 'gateway-test'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO template_provider_bindings \
         (template_id, provider_type, provider_source, provider_id, gateway_model_ref, created_at, updated_at) \
         SELECT t.id, 'llm', 'gateway', NULL, 'cc/template-model', 0, 0 \
         FROM agent_templates t WHERE t.key = 'gateway-test'",
    )
    .execute(pool)
    .await
    .unwrap();

    let (_, active) = gateway_catalog(&database).await.unwrap();

    assert!(active.contains("gateway:cc/template-model"));
    assert!(!active.contains("gateway:cx/unbound-model"));
}
