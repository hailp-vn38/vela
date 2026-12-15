//! G5 and G6 for `gateway:` refs. A model the catalog does not serve never reaches upstream (G5),
//! and a ref reads its model from `llm_gateway_models` alone (G6).

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::StreamExt;
use orchestrator::{OperationUpdate, ToolOperation, ToolOperationStatus};

use super::{
    GatewayLlmProvider,
    tests::{CLAUDE, anthropic_account, config, hub_with_row, start_upstream},
};
use crate::providers::{
    ProviderBuildContext,
    gateway_model_config::GatewayModelConfig,
    llm::{
        AgentOutputKind, AgentTaskError, AgentTurnAction, AgentTurnRequest, LlmError,
        LlmOperation, LlmProvider, LlmRequest, OperationJournal,
        muse::client::{MuseVmReceiver, MuseVmSender, MuseVmTransport, VmError},
    },
    test_hub::create_test_hub_with_pool,
};
use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};

/// A Muse transport that counts its connection attempts and refuses each one.
struct CountingMuseTransport {
    connects: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl MuseVmTransport for CountingMuseTransport {
    async fn connect(
        &self,
        _wss_url: &str,
    ) -> Result<(Box<dyn MuseVmSender>, Box<dyn MuseVmReceiver>), VmError> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        Err(VmError::Transport(
            "test transport refuses every connection".to_owned(),
        ))
    }
}

/// A journal that accepts every update, for calls that must be refused before writing to it.
struct NullJournal;

#[async_trait::async_trait]
impl OperationJournal for NullJournal {
    async fn record(&self, _update: OperationUpdate) -> Result<(), LlmError> {
        Ok(())
    }
}

fn refused_turn() -> AgentTurnRequest {
    AgentTurnRequest {
        session_key: "g5_refused".to_owned(),
        action: AgentTurnAction::Send {
            prompt: "hi".to_owned(),
            output: AgentOutputKind::Message,
            filename: None,
        },
        wait_slice: Duration::from_secs(60),
        operation: ToolOperation {
            id: "g5-op".to_owned(),
            invocation_id: "g5-inv".to_owned(),
            provider_ref: None,
            account_key: None,
            remote_session_id: None,
            continuation_key: None,
            batch_index: 0,
            repairs_used: 0,
            batch_paths_json: None,
            user_turns_before: None,
            request_json: Some("{}".to_owned()),
            status: ToolOperationStatus::Submitting,
            artifact_ids_json: None,
            result_json: None,
            remote_deleted_at: None,
            last_activity_at: 0,
            deadline_at: i64::MAX,
            created_at: 0,
        },
    }
}

/// G5 for Muse: a disabled model is refused before any Muse connection, on every entry point.
#[tokio::test]
async fn g5_disabled_muse_model_is_refused_before_the_muse_transport() {
    let model = ModelRef::parse("mu/muse-chat").expect("model ref");
    let hub = hub_with_row(GatewayModelSettings {
        enabled: false,
        ..GatewayModelSettings::new(model.clone(), "Muse chat".to_owned())
    })
    .await;
    let connects = Arc::new(AtomicUsize::new(0));
    let transport = Arc::new(CountingMuseTransport {
        connects: Arc::clone(&connects),
    });
    let provider = GatewayLlmProvider::new_with_muse_transport(
        &model,
        &config(&model, &["chat"], None),
        &ProviderBuildContext::from_hub(&hub),
        transport,
    )
    .expect("muse provider");

    assert!(matches!(
        provider.stream(LlmRequest::text_turn("hi".to_owned())).await,
        Err(LlmError::Rejected)
    ));
    assert!(matches!(
        provider
            .execute_operation(LlmOperation::Chat {
                request: LlmRequest::text_turn("hi".to_owned()),
                reasoning: false,
            })
            .await,
        Err(LlmError::Rejected)
    ));
    let media = provider
        .durable_media()
        .expect("a Muse model exposes durable media");
    let video = LlmOperation::VideoGeneration {
        prompt: "a cat".to_owned(),
        width: 640,
        height: 360,
        duration_secs: 4,
        first_frame: None,
        continuation_key: None,
    };
    assert!(matches!(
        media.submit(&video, None, &NullJournal).await,
        Err(LlmError::Rejected)
    ));
    let task = provider
        .agent_task()
        .expect("a Muse model exposes its agent task");
    let progress = |_: &str| {};
    assert!(matches!(
        task.run_turn(&refused_turn(), &NullJournal, &progress).await,
        Err(AgentTaskError::Rejected(_))
    ));
    assert_eq!(
        connects.load(Ordering::SeqCst),
        0,
        "a refused model never reaches the Muse transport"
    );
}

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
        ..config(&model, &["chat"], None)
    };
    let provider = GatewayLlmProvider::new(&model, &config, &ProviderBuildContext::from_hub(&hub))
        .expect("provider");

    assert!(matches!(
        provider.stream(LlmRequest::text_turn("hi".to_owned())).await,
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
        ..config(&model, &["chat"], None)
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
