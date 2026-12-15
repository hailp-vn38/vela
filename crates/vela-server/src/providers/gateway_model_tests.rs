use super::{GATEWAY_MODEL_ADAPTER, gateway_model_snapshot, materialize_gateway_model};
use crate::{
    providers::{
        ProviderBuildContext,
        database_loader::ProviderMaterializationContext,
    },
    services::llm_gateway::{GatewayModel, GatewayModelSettings, ModelRef},
    workers::ProviderRuntimeAdmission,
};

fn row(id: i64, model_ref: &str) -> GatewayModel {
    GatewayModel {
        id,
        settings: GatewayModelSettings::new(
            ModelRef::parse(model_ref).unwrap(),
            "GPT-6 Luna".to_owned(),
        ),
        created_at: 1,
        updated_at: 1,
    }
}

#[test]
fn gateway_snapshot_materializes_its_llm_runtime_under_the_gateway_key() {
    let snapshot = gateway_model_snapshot(&row(7, "openai_codex/gpt-6-luna"));
    assert_eq!(snapshot.key, "gateway:cx/gpt-6-luna");
    assert_eq!(snapshot.adapter, GATEWAY_MODEL_ADAPTER);
    assert_eq!(snapshot.id, 7);
    assert!(snapshot.revision > 0);

    let context = ProviderBuildContext::isolated();
    let catalog = materialize_gateway_model(
        &snapshot,
        ProviderRuntimeAdmission::new(1, 1),
        &ProviderMaterializationContext {
            build_context: &context,
            metering: None,
        },
    )
    .unwrap();
    assert!(catalog.llm.contains_key("gateway:cx/gpt-6-luna"));
}

#[test]
fn a_changed_row_gets_a_new_revision() {
    let mut edited = row(7, "cx/gpt-6-luna");
    let before = gateway_model_snapshot(&edited);
    edited.settings.max_tokens = Some(4096);
    let after = gateway_model_snapshot(&edited);
    assert_eq!(before.key, after.key);
    assert_ne!(before.revision, after.revision);
}
