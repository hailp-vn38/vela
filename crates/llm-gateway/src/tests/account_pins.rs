use super::*;
use crate::{GatewayPin, GatewayPinSource};

/// A pin source that returns a fixed list, as vela-server does from its stored refs.
struct FixedPins(Vec<GatewayPin>);

#[async_trait::async_trait]
impl GatewayPinSource for FixedPins {
    async fn pins(&self) -> Vec<GatewayPin> {
        self.0.clone()
    }
}

fn pin(account_key: &str, provider_key: &str, display_name: &str) -> GatewayPin {
    GatewayPin {
        account_key: account_key.to_owned(),
        provider_key: provider_key.to_owned(),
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
    let own_ref = format!("gateway:cx/gpt-6-luna@{}", account.account_key);
    let hub = hub.with_pin_source(Arc::new(FixedPins(vec![
        pin(&account.account_key, &own_ref, "GPT-6 Luna"),
        pin(&account.account_key, &own_ref, "GPT-6 Luna"),
        pin(
            &other_account,
            "gateway:cx/gpt-5.6-luna@other",
            "GPT-5.6 Luna",
        ),
        pin(&account.account_key, "llm_legacy_pinned", "Legacy row"),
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
    assert_eq!(
        bound,
        vec![
            (own_ref, "GPT-6 Luna".to_owned(), "account".to_owned()),
            (
                "llm_legacy_pinned".to_owned(),
                "Legacy row".to_owned(),
                "account".to_owned()
            ),
        ]
    );
}
