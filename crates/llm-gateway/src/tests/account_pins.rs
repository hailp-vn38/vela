use super::*;
use crate::{GatewayPinSource, GatewayPinnedModel, ModelRef};

/// A pin source that returns a fixed list, as vela-server does from its stored refs.
struct FixedPins(Vec<GatewayPinnedModel>);

#[async_trait::async_trait]
impl GatewayPinSource for FixedPins {
    async fn pinned_models(&self) -> Vec<GatewayPinnedModel> {
        self.0.clone()
    }
}

fn pinned(model_ref: &str, display_name: &str) -> GatewayPinnedModel {
    GatewayPinnedModel {
        model_ref: ModelRef::parse(model_ref).expect("model ref"),
        display_name: display_name.to_owned(),
    }
}

#[tokio::test]
async fn account_screen_lists_only_the_gateway_refs_that_pin_it() {
    let db = test_pool().await;
    let cipher: Arc<dyn secrets::secrets::SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let mut drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    for vendor in GatewayVendor::ALL {
        drivers.insert(vendor, Arc::new(FakeOAuthVendorDriver::new(vendor)));
    }
    let hub = LlmGatewayHub::with_drivers(Some(db), cipher, drivers);
    let ch = hub
        .start_oauth_login(StartOAuthLoginRequest {
            vendor: GatewayVendor::OpenaiCodex,
            label: "Codex".to_owned(),
            redirect_uri: None,
        })
        .await
        .expect("login session");
    let account = hub
        .complete_oauth_login(
            &ch.session_id,
            OAuthCallbackSubmission {
                callback_url_or_code: "code_pinned".to_owned(),
                state: None,
            },
        )
        .await
        .expect("account");
    let other_account = format!("{}_other", account.account_key);
    let hub = hub.with_pin_source(Arc::new(FixedPins(vec![
        pinned(&format!("cx/gpt-6-luna@{}", account.account_key), "GPT-6 Luna"),
        pinned(&format!("cx/gpt-6-luna@{}", account.account_key), "GPT-6 Luna"),
        pinned("cx/gpt-5.6-luna", "GPT-5.6 Luna"),
        pinned(&format!("cx/gpt-5.6-luna@{other_account}"), "GPT-5.6 Luna"),
    ])));

    let views = hub
        .list_accounts(Some(GatewayVendor::OpenaiCodex))
        .await
        .expect("list accounts");
    let view = views
        .iter()
        .find(|view| view.account_key == account.account_key)
        .expect("the account is listed");

    let bound: Vec<(String, String, String)> = view
        .bound_providers
        .iter()
        .map(|b| {
            (
                b.provider_key.clone(),
                b.display_name.clone(),
                b.binding_mode.clone(),
            )
        })
        .collect();
    let expected_key = format!("gateway:cx/gpt-6-luna@{}", account.account_key);
    assert_eq!(
        bound,
        vec![(expected_key, "GPT-6 Luna".to_owned(), "account".to_owned())]
    );
}
