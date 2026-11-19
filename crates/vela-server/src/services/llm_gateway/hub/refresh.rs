use super::*;

impl LlmGatewayHub {
    /// Out-of-band proactive renewal for accounts whose `expires_at` is within `margin_secs`,
    /// plus self-healing watchdog recovery for accounts parked in `reauth_required` that their
    /// driver says can still be refreshed (see `OAuthVendorDriver::can_self_heal_reauth`).
    pub async fn proactive_refresh_expiring(
        &self,
        margin_secs: i64,
    ) -> Result<usize, GatewayError> {
        let now = Instant::now();
        let now_epoch = unix_seconds().unwrap_or(0);
        let default_margin = margin_secs.max(0);
        let due_keys: Vec<(String, Option<i64>)> = {
            let guard = self
                .leases
                .records
                .read()
                .unwrap_or_else(|p| p.into_inner());
            let health = self.leases.health.read().unwrap_or_else(|p| p.into_inner());
            guard
                .accounts
                .values()
                .filter_map(|acc| {
                    let account_health = health.get(&acc.account_key);
                    if !acc.enabled
                        || account_health
                            .is_some_and(|state| state.cooldown_remaining_secs(now) > 0)
                    {
                        return None;
                    }
                    let drv = self.drivers.get(&acc.vendor);
                    let observed_unauthorized =
                        account_health.is_some_and(|state| state.needs_reauth(acc));
                    let observed_error = account_health
                        .and_then(|state| state.last_error.as_deref())
                        .or(acc.last_error.as_deref());
                    if acc.status == GatewayAccountStatus::Active && !observed_unauthorized {
                        let eff_margin = drv
                            .map(|d| d.proactive_refresh_margin_secs(default_margin))
                            .unwrap_or(default_margin);
                        let eff_threshold = now_epoch + eff_margin;
                        if acc.expires_at.is_some_and(|exp| exp <= eff_threshold) {
                            return Some((acc.account_key.clone(), Some(eff_threshold)));
                        }
                    } else if (acc.status == GatewayAccountStatus::ReauthRequired
                        || observed_unauthorized)
                        && let (Some(d), Some(b)) = (drv, acc.bundle.as_ref())
                        && d.can_self_heal_reauth(b, observed_error)
                    {
                        return Some((acc.account_key.clone(), None));
                    }
                    None
                })
                .collect()
        };

        let mut refreshed = 0usize;
        for (key, skip_after) in due_keys {
            if self
                .refresh_account_internal(&key, skip_after)
                .await
                .is_ok()
            {
                refreshed += 1;
            }
        }
        Ok(refreshed)
    }

    pub fn spawn_proactive_refresh_loop(
        self: &Arc<Self>,
        interval: Duration,
        margin_secs: i64,
        stopping: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval.max(Duration::from_secs(15)));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                // Stop only between passes: aborting mid-refresh could drop a rotated refresh
                // token after the upstream issued it but before it reached SQLite.
                tokio::select! {
                    _ = stopping.cancelled() => break,
                    _ = ticker.tick() => {}
                }
                let _ = hub.proactive_refresh_expiring(margin_secs).await;
            }
        })
    }

    pub(super) async fn refresh_account_internal(
        &self,
        account_key: &str,
        skip_if_expires_after: Option<i64>,
    ) -> Result<GatewayAccountView, GatewayError> {
        let lock = self.refresh_lock_for(account_key);
        let _single_flight = lock.lock().await;

        let (vendor, current_bundle, current_expires_at) = {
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
            (acc.vendor, bundle, acc.expires_at)
        };

        // Double-checked locking: if another task already refreshed this account, return immediately.
        if let (Some(threshold), Some(exp)) = (skip_if_expires_after, current_expires_at)
            && exp > threshold
        {
            return self.get_account_view(account_key).await;
        }

        let driver = self.driver_for(vendor)?;
        match driver.refresh_token(&current_bundle).await {
            Ok(exchanged) => {
                self.leases
                    .persist_refreshed_bundle(account_key, vendor, exchanged)
                    .await?;
                self.get_account_view(account_key).await
            }
            Err(err) => {
                self.leases
                    .record_refresh_failure(account_key, driver.as_ref(), &err)
                    .await;
                Err(err)
            }
        }
    }

    pub async fn refresh_account_now(
        &self,
        account_key: &str,
    ) -> Result<GatewayAccountView, GatewayError> {
        if !valid_account_key(account_key) {
            return Err(GatewayError::AccountNotFound);
        }
        self.refresh_account_internal(account_key, None).await
    }
}
