use super::*;

impl LlmGatewayHub {
    pub(super) async fn persist_discovered_context_id(&self, account_key: &str, context_id: &str) {
        // A refresh that rotates the token meanwhile must not be overwritten with the old one.
        let _refresh = self.leases.refresh_lock_for(account_key).lock_owned().await;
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
            let _ =
                crate::store::accounts::set_credential(pool, account_key, &credential_json).await;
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
