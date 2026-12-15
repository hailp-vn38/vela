use super::test_pool;
use crate::{GatewayError, GatewayModelSettings, GatewayModels, GatewayVendor, ModelRef};

fn settings(model_ref: &str) -> GatewayModelSettings {
    GatewayModelSettings::new(
        ModelRef::parse(model_ref).expect("model ref"),
        "Display".to_owned(),
    )
}

#[tokio::test]
async fn llm_gateway_models_create_then_get_round_trips_settings() {
    let models = GatewayModels::new(Some(test_pool().await));
    let mut input = settings("cx/gpt-6-luna");
    input.tags = vec!["chat".to_owned(), "vision".to_owned()];
    input.max_tokens = Some(4096);
    input.temperature_percent = Some(70);
    input.reasoning_effort = Some("medium".to_owned());
    input.context_limit_tokens = Some(200_000);
    input.first_byte_ms = Some(30_000);

    let created = models.create(input).await.expect("create model");
    let fetched = models
        .get(&ModelRef::parse("CX/gpt-6-luna@codex_main").expect("pinned ref"))
        .await
        .expect("get model")
        .expect("row exists");

    assert_eq!(fetched, created);
    assert_eq!(fetched.settings.model_ref.to_string(), "cx/gpt-6-luna");
    assert_eq!(fetched.settings.tags, vec!["chat", "vision"]);
}

#[tokio::test]
async fn llm_gateway_models_rejects_unknown_tag() {
    let models = GatewayModels::new(Some(test_pool().await));
    let mut input = settings("cx/gpt-6-luna");
    input.tags = vec!["chat".to_owned(), "telepathy".to_owned()];

    assert_eq!(
        models.create(input).await,
        Err(GatewayError::ValidationFailed)
    );
}

#[tokio::test]
async fn llm_gateway_models_accept_only_an_empty_options_object() {
    let models = GatewayModels::new(Some(test_pool().await));
    let with_options = |model: &str, options: &str| {
        let mut input = settings(model);
        input.options_json = Some(options.to_owned());
        input
    };

    assert!(
        models
            .create(with_options("cx/gpt-6-luna", "{}"))
            .await
            .is_ok()
    );
    for invalid in [
        r#"{"account_concurrency":2}"#,
        r#"{"other":1}"#,
        "[]",
        "not json",
    ] {
        assert_eq!(
            models
                .create(with_options("gm/gemini-3-pro", invalid))
                .await,
            Err(GatewayError::ValidationFailed),
            "{invalid}"
        );
    }
}

#[tokio::test]
async fn llm_gateway_models_update_delete_and_duplicates() {
    let models = GatewayModels::new(Some(test_pool().await));
    let created = models
        .create(settings("gm/gemini-3-pro"))
        .await
        .expect("create model");
    assert_eq!(
        models.create(settings("gm/gemini-3-pro")).await,
        Err(GatewayError::ValidationFailed),
        "model_ref is unique"
    );

    let mut patched = settings("gm/gemini-3-pro");
    patched.enabled = false;
    patched.display_name = "Renamed".to_owned();
    let updated = models
        .update(created.id, patched)
        .await
        .expect("update model");
    assert_eq!(updated.id, created.id);
    assert!(!updated.settings.enabled);
    assert_eq!(updated.settings.display_name, "Renamed");
    assert_eq!(updated.settings.model_ref.vendor(), GatewayVendor::Gemini);

    models.delete(created.id).await.expect("delete model");
    assert_eq!(
        models
            .get(&ModelRef::parse("gm/gemini-3-pro").expect("ref"))
            .await,
        Ok(None)
    );
    assert_eq!(
        models.delete(created.id).await,
        Err(GatewayError::PoolModelNotFound)
    );
}
