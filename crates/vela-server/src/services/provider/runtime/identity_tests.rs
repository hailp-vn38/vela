use super::*;

fn snapshot(adapter: &str) -> DesiredProvider {
    DesiredProvider {
        id: 7,
        key: "gateway:cc/model".into(),
        kind: "llm".into(),
        adapter: adapter.into(),
        config_json: "{}".into(),
        secret_ref: None,
        revision: 3,
    }
}

#[test]
fn a_gateway_model_never_takes_the_identity_of_a_provider_row_with_the_same_id() {
    assert_eq!(
        ProviderVersion::of(&snapshot(GATEWAY_MODEL_ADAPTER)),
        ProviderVersion::gateway("gateway:cc/model".into(), 3)
    );
    assert_eq!(
        ProviderVersion::of(&snapshot("openai")),
        ProviderVersion::database(7, 3)
    );
}
