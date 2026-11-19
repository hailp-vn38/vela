use super::*;

impl LlmGatewayHub {
    pub(super) async fn persist_discovered_context_id(&self, account_key: &str, context_id: &str) {
        let (vendor, updated_bundle) = {
            let guard = self
                .leases
                .records
                .read()
                .unwrap_or_else(|p| p.into_inner());
            let Some(acc) = guard.accounts.get(account_key) else {
                return;
            };
            let Some(mut b) = acc.bundle.clone() else {
                return;
            };
            b.account_context_id = Some(context_id.to_owned());
            (acc.vendor, b)
        };
        let Ok(credential_json) = updated_bundle.seal(self.secret_resolver.as_ref(), account_key)
        else {
            return;
        };
        let extra_headers = self
            .drivers
            .get(&vendor)
            .map(|drv| drv.extra_headers_for(&updated_bundle))
            .unwrap_or_default();
        if let Some(pool) = &self.pool {
            let _ = sqlx::query(
                "UPDATE llm_gateway_accounts SET credential_json = ? WHERE account_key = ?",
            )
            .bind(&credential_json)
            .bind(account_key)
            .execute(pool)
            .await;
        }
        let mut guard = self
            .leases
            .records
            .write()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(acc) = guard.accounts.get_mut(account_key) {
            acc.credential_json = credential_json;
            acc.bundle = Some(updated_bundle);
            acc.extra_headers = extra_headers;
        }
    }

    pub(crate) async fn persist_muse_runtime_credential(
        &self,
        account_key: &str,
        cred: crate::providers::llm::gateway::muse::config::MuseAccountCredential,
        discovered_email: Option<String>,
    ) {
        let is_muse = {
            let guard = self
                .leases
                .records
                .read()
                .unwrap_or_else(|p| p.into_inner());
            guard
                .accounts
                .get(account_key)
                .is_some_and(|acc| acc.vendor == GatewayVendor::Muse)
        };
        if !is_muse {
            return;
        }
        let Ok(exchanged) = super::super::vendors::muse::MuseOAuthDriver::build_exchanged_account(
            cred,
            discovered_email,
        ) else {
            return;
        };
        let _ = self
            .leases
            .persist_refreshed_bundle(account_key, GatewayVendor::Muse, exchanged)
            .await;
    }

    pub async fn clear_cooldown(
        &self,
        account_key: &str,
    ) -> Result<GatewayAccountView, GatewayError> {
        {
            let guard = self
                .leases
                .records
                .read()
                .unwrap_or_else(|p| p.into_inner());
            guard
                .accounts
                .get(account_key)
                .ok_or(GatewayError::AccountNotFound)?;
        }
        {
            let mut health = self
                .leases
                .health
                .write()
                .unwrap_or_else(|p| p.into_inner());
            let state = health.entry(account_key.to_owned()).or_default();
            state.cooldown_until = None;
            state.observed_unauthorized = None;
            state.last_error = None;
        }
        self.get_account_view(account_key).await
    }
}
