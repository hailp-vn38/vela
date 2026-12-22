use super::*;
use crate::vendors::GatewayUpstreamModel;

impl LlmGatewayHub {
    /// The models `vendor` itself lists, asked with the pool's active accounts in priority order
    /// until one answers. Fails with `PoolExhausted` when the pool has no active account.
    pub async fn list_upstream_models(
        &self,
        vendor: GatewayVendor,
    ) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
        let mut accounts: Vec<(i64, String)> = self
            .leases
            .records
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .accounts
            .values()
            .filter(|acc| {
                acc.vendor == vendor && acc.enabled && acc.status == GatewayAccountStatus::Active
            })
            .map(|acc| (acc.priority, acc.account_key.clone()))
            .collect();
        accounts.sort();

        let mut last_error = GatewayError::PoolExhausted;
        for (_, account_key) in accounts {
            match self.account_upstream_models(vendor, &account_key).await {
                Ok(models) => return Ok(models),
                Err(err) => last_error = err,
            }
        }
        Err(last_error)
    }

    /// Asks with one account, refreshing its token first when it is expiring, or once after the
    /// vendor rejects it.
    async fn account_upstream_models(
        &self,
        vendor: GatewayVendor,
        account_key: &str,
    ) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
        let driver = self.driver_for(vendor)?;
        let (bundle, expires_at) = self.account_credential(account_key)?;
        let can_refresh = bundle.refresh_token.is_some() || bundle.upstream_oauth_token.is_some();
        let refresh_before = unix_seconds().unwrap_or(0) + 60;
        if can_refresh && expires_at.is_some_and(|exp| exp <= refresh_before) {
            let _ = self
                .refresh_account_internal(account_key, Some(refresh_before))
                .await;
        }

        let (bundle, _) = self.account_credential(account_key)?;
        match driver.list_models(&bundle).await {
            Err(GatewayError::AccountReauthRequired) if can_refresh => {
                self.refresh_account_internal(account_key, None).await?;
                let (bundle, _) = self.account_credential(account_key)?;
                driver.list_models(&bundle).await
            }
            other => other,
        }
    }

    fn account_credential(
        &self,
        account_key: &str,
    ) -> Result<(OAuthTokenBundle, Option<i64>), GatewayError> {
        let guard = self
            .leases
            .records
            .read()
            .unwrap_or_else(|p| p.into_inner());
        let acc = guard
            .accounts
            .get(account_key)
            .ok_or(GatewayError::AccountNotFound)?;
        let bundle = acc
            .bundle
            .clone()
            .ok_or(GatewayError::AccountReauthRequired)?;
        Ok((bundle, acc.expires_at))
    }
}
