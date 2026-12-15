use std::sync::Arc;

use super::MuseProvider;
use crate::providers::llm::{LlmProvider, LlmRequest};
use crate::providers::{gateway_model_config::GatewayModelConfig, test_hub::create_test_hub};
use ::llm_gateway::{GatewayBinding, GatewayVendor, ImportCookieAccountRequest};

#[tokio::test]
async fn muse_model_executes_chat_vision_image_video_and_rotates_on_quota() {
    use serde_json::json;

    use crate::providers::llm::{
        LlmCapabilityTag, LlmOperation, LlmOutput, MediaPart, ReferenceImage,
        muse::{
            client::MuseVmTransport,
            tests::{
                FakeMuseVmTransport, FakeStreamTurn, FakeVmAccount, VALID_MP4_BYTES,
                VALID_PNG_BYTES,
            },
        },
    };

    let hub = create_test_hub().await;
    // Register 2 Muse accounts in `pool:muse`
    let acc1 = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse #1".to_owned(),
            cookies: "hatch_sess=s1; hatch_gw=g1; hatch_vml=v1; hatch_native_auth_device=d1"
                .to_owned(),
        })
        .await
        .expect("acc1");
    hub.update_account(
        &acc1.account_key,
        llm_gateway::UpdateGatewayAccountPatch {
            label: None,
            enabled: None,
            priority: Some(10),
        },
    )
    .await
    .expect("priority 10");

    let _acc2 = hub
        .import_cookie_account(ImportCookieAccountRequest {
            vendor: GatewayVendor::Muse,
            label: "Muse #2".to_owned(),
            cookies: "hatch_sess=s2; hatch_gw=g2; hatch_vml=v2; hatch_native_auth_device=d2"
                .to_owned(),
        })
        .await
        .expect("acc2");

    // Account 1: returns QuotaExceeded -> puts acc1 into cooldown in LlmGatewayHub
    let vm_acc1 = FakeVmAccount::new(vec![FakeStreamTurn::chat_reply(
        vec!["You've hit your usage limit for this billing period."],
        "You've hit your usage limit for this billing period.",
    )]);

    // Account 2: Chat + ImageGeneration + VideoGeneration turns
    let vm_acc2 = FakeVmAccount::new(vec![
        FakeStreamTurn::chat_reply(
            vec!["Xin chào từ Muse Gateway!"],
            "Xin chào từ Muse Gateway!",
        ),
        FakeStreamTurn::media_reply(
            vec![json!({
                "id": "img-1",
                "kind": "image",
                "image_path": "sandbox:///home/user/out.png"
            })],
            vec![vec![
                json!({"role": "user", "display_text": "prompt"}),
                json!({"role": "assistant", "status": "completed", "display_text": "Here is the image [ALL_MEDIA_ATTACHED]"}),
            ]],
            vec![],
        ),
        FakeStreamTurn::media_reply(
            vec![json!({
                "id": "vid-1",
                "kind": "video",
                "video_path": "sandbox:///home/user/out.mp4"
            })],
            vec![vec![
                json!({"role": "user", "display_text": "prompt"}),
                json!({"role": "assistant", "status": "completed", "display_text": "Here is the video [ALL_MEDIA_ATTACHED]"}),
            ]],
            vec![],
        ),
    ])
    .with_file("/home/user/out.png", VALID_PNG_BYTES.to_vec())
    .with_file("/home/user/out.mp4", VALID_MP4_BYTES.to_vec());

    let transport: Arc<dyn MuseVmTransport> = FakeMuseVmTransport::new(vec![vm_acc1, vm_acc2]);

    let cfg = GatewayModelConfig {
        binding: GatewayBinding::Pool(GatewayVendor::Muse),
        model: "muse-chat".to_owned(),
        base_url: None,
        timeout_ms: 10_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: None,
        context_limit_tokens: None,
        reasoning_effort: None,
        temperature_percent: None,
        tags: None, // defaults to [chat, vision, image, video] for pool:muse
        account_concurrency: Some(2),
    };
    let provider = MuseProvider::with_hub_and_muse_transport(&cfg, Arc::clone(&hub), transport)
        .expect("provider");

    assert!(provider.supports_tag(LlmCapabilityTag::Chat));
    assert!(provider.supports_tag(LlmCapabilityTag::Vision));
    assert!(provider.supports_tag(LlmCapabilityTag::Image));
    assert!(provider.supports_tag(LlmCapabilityTag::Video));

    // 1. First Chat call hits acc1 -> QuotaExceeded -> marks acc1 in Cooldown AND automatically retries on acc2 within the same call
    let out_chat = provider
        .execute_operation(LlmOperation::Chat {
            request: LlmRequest::text_turn("hello".to_owned()),
            reasoning: false,
        })
        .await
        .expect("chat automatically fails over from acc1 (QuotaExceeded) to acc2");
    assert_eq!(
        out_chat,
        LlmOutput::Text("Xin chào từ Muse Gateway!".to_owned())
    );
    let views = hub.list_accounts(Some(GatewayVendor::Muse)).await.unwrap();
    let v1 = views
        .iter()
        .find(|a| a.account_key == acc1.account_key)
        .unwrap();
    assert!(
        v1.cooldown_remaining_secs > 0,
        "acc1 must be in cooldown after QuotaExceeded"
    );

    // 2. ImageGeneration via LlmGatewayProvider (`pool:muse`)
    let out_img = provider
        .execute_operation(LlmOperation::ImageGeneration {
            prompt: "a futuristic robot".to_owned(),
            width: 512,
            height: 512,
            reference_images: vec![ReferenceImage {
                bytes: VALID_PNG_BYTES.to_vec(),
                mime_type: "image/png".to_owned(),
            }],
            transparent_background: false,
        })
        .await
        .expect("image generation via acc2");
    assert_eq!(
        out_img,
        LlmOutput::from_media_parts(
            vec![MediaPart {
                bytes: VALID_PNG_BYTES.to_vec(),
                mime_type: "image/png".to_owned(),
            }],
            Some("Here is the image".to_owned()),
        )
        .unwrap()
    );

    // 3. VideoGeneration via LlmGatewayProvider (`pool:muse`)
    let out_vid = provider
        .execute_operation(LlmOperation::VideoGeneration {
            prompt: "a drone flight".to_owned(),
            width: 1280,
            height: 720,
            duration_secs: 5,
            first_frame: None,
            continuation_key: None,
        })
        .await
        .expect("video generation via acc2");
    assert_eq!(
        out_vid,
        LlmOutput::from_media_parts(
            vec![MediaPart {
                bytes: VALID_MP4_BYTES.to_vec(),
                mime_type: "video/mp4".to_owned(),
            }],
            Some("Here is the video".to_owned()),
        )
        .unwrap()
    );
}
