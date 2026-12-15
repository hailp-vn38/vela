use super::super::*;
use crate::{
    config::{DatabaseConfig, OrchestratorSectionConfig},
    providers::config_catalog::ProviderRef,
    services::{
        task_flow::gateway_model_entries,
    },
};
use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};

async fn database_with_template() -> Database {
    let database = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO agent_templates (id,key,name,language,prompt,enabled,created_at,updated_at) \
         VALUES (1,'tpl','Default','vi','prompt',1,1,1);",
    )
    .execute(database.pool())
    .await
    .unwrap();
    database
}

#[tokio::test]
async fn template_binds_a_gateway_model_and_the_agent_catalog_resolves_its_key() {
    let database = database_with_template().await;
    GatewayModels::new(Some(database.pool().clone()))
        .create(GatewayModelSettings::new(
            ModelRef::parse("cx/gpt-6-luna").unwrap(),
            "GPT".to_owned(),
        ))
        .await
        .unwrap();
    let reference = ProviderRef::parse("gateway:cx/gpt-6-luna", Some("llm")).unwrap();

    database
        .bind_template_provider("tpl", "llm", &reference, 1, "req-1")
        .await
        .expect("a gateway model in the catalog binds to the template");

    let bound = database.template_providers(1).await.unwrap();
    assert_eq!(
        bound,
        [("llm".to_owned(), "gateway:cx/gpt-6-luna".to_owned(), 1_i64)]
    );
    let catalog = gateway_model_entries(&database, &OrchestratorSectionConfig::default()).await;
    assert!(catalog.iter().any(|entry| entry.provider_ref == bound[0].1));
}

#[tokio::test]
async fn template_rejects_a_gateway_model_the_catalog_does_not_serve() {
    let database = database_with_template().await;
    let reference = ProviderRef::parse("gateway:cx/not-in-catalog", Some("llm")).unwrap();

    let error = database
        .bind_template_provider("tpl", "llm", &reference, 1, "req-1")
        .await
        .expect_err("a model outside the catalog is not a template provider");

    assert!(
        matches!(
            error,
            crate::database::writes::WriteError::Invalid("invalid_provider")
        ),
        "unexpected error: {error:?}"
    );
}
