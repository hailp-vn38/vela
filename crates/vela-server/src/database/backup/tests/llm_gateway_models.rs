//! The `llm_gateway_models` rows of a backup. They survive export and import unchanged, and a
//! replace import drops the rows the backup does not hold.

use super::super::*;
use super::support::{cleanup_db_file, export_json, import, model_rows, open_temp_db};
use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};

fn settings(model: &str, display: &str, tags: &[&str]) -> GatewayModelSettings {
    let mut settings =
        GatewayModelSettings::new(ModelRef::parse(model).expect("ref"), display.to_owned());
    settings.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
    settings
}

#[tokio::test]
async fn llm_gateway_models_survive_export_and_import_unchanged() {
    let (src, src_path) = open_temp_db("roundtrip-src").await;
    let (dst, dst_path) = open_temp_db("roundtrip-dst").await;
    let models = GatewayModels::new(Some(src.pool().clone()));
    let mut luna = settings(
        "cx/gpt-6-luna",
        "GPT-6 Luna",
        &["chat", "reasoning", "vision"],
    );
    luna.max_tokens = Some(128_000);
    luna.context_limit_tokens = Some(1_050_000);
    luna.reasoning_effort = Some("high".to_owned());
    luna.timeout_profile = Some("agentic".to_owned());
    models.create(luna).await.expect("luna");
    let mut copilot = settings("gh/gpt-4o-mini", "Copilot Mini", &["chat"]);
    copilot.options_json = Some("{}".to_owned());
    copilot.enabled = false;
    models.create(copilot).await.expect("copilot");
    let before = model_rows(&src).await;

    let payload = export_json(&src).await;
    import(&dst, &payload, ImportMode::Merge)
        .await
        .expect("import");

    assert_eq!(model_rows(&dst).await, before);
    assert_eq!(before.len(), 2);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}

#[tokio::test]
async fn replace_import_drops_model_rows_the_backup_does_not_hold() {
    let (src, src_path) = open_temp_db("replace-src").await;
    let (dst, dst_path) = open_temp_db("replace-dst").await;
    GatewayModels::new(Some(src.pool().clone()))
        .create(settings("cx/gpt-6-luna", "GPT-6 Luna", &["chat"]))
        .await
        .expect("source model");
    GatewayModels::new(Some(dst.pool().clone()))
        .create(settings("gm/gemini-3.8-flash-tiered", "Gemini", &["chat"]))
        .await
        .expect("target model");
    let payload = export_json(&src).await;

    import(&dst, &payload, ImportMode::Replace)
        .await
        .expect("replace import");

    assert_eq!(model_rows(&dst).await, model_rows(&src).await);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}
