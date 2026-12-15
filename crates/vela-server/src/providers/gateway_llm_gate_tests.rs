//! G5 and G6 for `gateway:` refs. A model the catalog does not serve never reaches upstream (G5),
//! and a ref reads its model from `llm_gateway_models` alone (G6).

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;

use super::{
    GatewayLlmProvider,
    tests::{CLAUDE, anthropic_account, config, hub_with_row, start_upstream},
};
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{LlmError, LlmProvider, LlmRequest},
    test_hub::create_test_hub_with_pool,
};
use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};

/// G5 for the other vendors: a disabled model is refused before the facade leases an account, so
/// the upstream never sees the call.
#[tokio::test]
async fn g5_disabled_model_is_refused_before_upstream() {
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    let hub = hub_with_row(GatewayModelSettings {
        enabled: false,
        ..GatewayModelSettings::new(model.clone(), "Claude gateway model".to_owned())
    })
    .await;
    anthropic_account(&hub, "g5_disabled").await;
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        ..config(&model, &["chat"])
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    assert!(matches!(
        provider
            .stream(LlmRequest::text_turn("hi".to_owned()))
            .await,
        Err(LlmError::Rejected)
    ));
    assert!(
        bodies.lock().expect("capture lock").is_empty(),
        "a refused model reaches no upstream"
    );
}

/// G6: a `gateway:` ref reads its model from `llm_gateway_models` alone. The `providers` table is
/// renamed away and the provider config names another model and cap, yet the call reaches upstream
/// with the row's model and output cap.
#[tokio::test]
async fn g6_gateway_ref_reads_only_the_model_catalog() {
    let (hub, pool) = create_test_hub_with_pool().await;
    let model = ModelRef::parse(&format!("cc/{CLAUDE}")).expect("model ref");
    GatewayModels::new(Some(pool.clone()))
        .create(GatewayModelSettings {
            max_tokens: Some(512),
            ..GatewayModelSettings::new(model.clone(), "Claude gateway model".to_owned())
        })
        .await
        .expect("model row");
    anthropic_account(&hub, "g6_code").await;
    sqlx::query("ALTER TABLE providers RENAME TO providers_retired")
        .execute(&pool)
        .await
        .expect("rename the providers table");
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let base_url = start_upstream(Arc::clone(&bodies)).await;
    let config = GatewayModelConfig {
        base_url: Some(base_url),
        model: "config-only-model".to_owned(),
        max_tokens: Some(9_999),
        ..config(&model, &["chat"])
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    let mut stream = provider
        .stream(LlmRequest::text_turn("hi".to_owned()))
        .await
        .expect("the call needs only the catalog row");
    while let Some(event) = stream.next().await {
        event.expect("event");
    }

    let upstream = bodies.lock().expect("capture lock");
    assert_eq!(upstream.len(), 1, "the call reaches the upstream once");
    assert_eq!(upstream[0]["model"], CLAUDE);
    assert_eq!(upstream[0]["max_tokens"], 512);
}
