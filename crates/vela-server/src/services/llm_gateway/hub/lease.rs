use std::collections::HashSet;

use super::*;

#[derive(Clone, Copy)]
enum LeaseMode {
    Normal,
    Polling,
}

struct SelectionContext<'a> {
    records: &'a GatewayRecords,
    health: &'a HashMap<String, AccountHealth>,
    quotas: &'a HashMap<String, GatewayAccountQuota>,
    now: Instant,
    excluded: &'a HashSet<String>,
    mode: LeaseMode,
}

/// Selects a record using only the supplied in-memory state. `cursor` is a value
/// supplied by the caller so probes can inspect availability without advancing it.
fn select<'a>(
    context: &SelectionContext<'a>,
    binding: &GatewayBinding,
    cursor: usize,
) -> Result<&'a LoadedGatewayAccount, NoLease> {
    let is_ready = |account: &&LoadedGatewayAccount| {
        if context.excluded.contains(&account.account_key)
            || !account.enabled
            || account.status != GatewayAccountStatus::Active
            || account.bundle.is_none()
        {
            return false;
        }
        let account_health = context.health.get(&account.account_key);
        if account_health.is_some_and(|state| state.needs_reauth(account)) {
            return false;
        }
        matches!(context.mode, LeaseMode::Polling)
            || account_health.is_none_or(|state| state.cooldown_remaining_secs(context.now) == 0)
    };

    match binding {
        GatewayBinding::Account(account_key) => {
            let account = context
                .records
                .accounts
                .get(account_key)
                .ok_or(NoLease::Unavailable)?;
            if !account.enabled || account.status == GatewayAccountStatus::Disabled {
                return Err(NoLease::Unavailable);
            }
            if account.status == GatewayAccountStatus::ReauthRequired
                || account.bundle.is_none()
                || context
                    .health
                    .get(account_key)
                    .is_some_and(|state| state.needs_reauth(account))
            {
                return Err(NoLease::NeedsReauth);
            }
            if matches!(context.mode, LeaseMode::Normal)
                && context
                    .health
                    .get(account_key)
                    .is_some_and(|state| state.cooldown_remaining_secs(context.now) > 0)
            {
                return Err(NoLease::CoolingDown);
            }
            if context.excluded.contains(account_key) {
                return Err(NoLease::Unavailable);
            }
            Ok(account)
        }
        GatewayBinding::Pool(vendor) => {
            let keys = context
                .records
                .ordered_keys_by_vendor
                .get(vendor)
                .ok_or(NoLease::Unavailable)?;
            let mut ready: Vec<&LoadedGatewayAccount> = keys
                .iter()
                .filter_map(|key| context.records.accounts.get(key))
                .filter(is_ready)
                .collect();
            if ready.is_empty() {
                let accounts: Vec<&LoadedGatewayAccount> = keys
                    .iter()
                    .filter_map(|key| context.records.accounts.get(key))
                    .filter(|account| {
                        !context.excluded.contains(&account.account_key)
                            && account.enabled
                            && account.status != GatewayAccountStatus::Disabled
                    })
                    .collect();
                if accounts.iter().any(|account| {
                    account.status == GatewayAccountStatus::Active
                        && account.bundle.is_some()
                        && !context
                            .health
                            .get(&account.account_key)
                            .is_some_and(|state| state.needs_reauth(account))
                        && matches!(context.mode, LeaseMode::Normal)
                        && context
                            .health
                            .get(&account.account_key)
                            .is_some_and(|state| state.cooldown_remaining_secs(context.now) > 0)
                }) {
                    return Err(NoLease::CoolingDown);
                }
                if accounts.iter().any(|account| {
                    account.status == GatewayAccountStatus::ReauthRequired
                        || account.bundle.is_none()
                        || context
                            .health
                            .get(&account.account_key)
                            .is_some_and(|state| state.needs_reauth(account))
                }) {
                    return Err(NoLease::NeedsReauth);
                }
                return Err(NoLease::Unavailable);
            }

            let quota_available: Vec<&LoadedGatewayAccount> = ready
                .iter()
                .copied()
                .filter(|account| {
                    context
                        .quotas
                        .get(&account.account_key)
                        .is_none_or(|quota| !quota.limit_reached)
                })
                .collect();
            if !quota_available.is_empty() {
                ready = quota_available;
            }
            Ok(ready[cursor % ready.len()])
        }
    }
}

fn gateway_error_for_no_lease(
    error: NoLease,
    binding: &GatewayBinding,
    records: &GatewayRecords,
) -> GatewayError {
    match error {
        NoLease::CoolingDown => GatewayError::AccountCoolingDown,
        NoLease::NeedsReauth => GatewayError::AccountReauthRequired,
        NoLease::Unavailable => match binding {
            GatewayBinding::Account(account_key) => match records.accounts.get(account_key) {
                None => GatewayError::AccountNotFound,
                Some(account)
                    if !account.enabled || account.status == GatewayAccountStatus::Disabled =>
                {
                    GatewayError::AccountDisabled
                }
                Some(_) => GatewayError::PoolExhausted,
            },
            GatewayBinding::Pool(_) => GatewayError::PoolExhausted,
        },
    }
}

impl LlmGatewayHub {
    /// Returns a binding's vendor from the in-memory records without acquiring a lease.
    pub fn vendor_of(&self, binding: &GatewayBinding) -> Option<GatewayVendor> {
        match binding {
            GatewayBinding::Pool(vendor) => Some(*vendor),
            GatewayBinding::Account(account_key) => self
                .snapshot
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .accounts
                .get(account_key)
                .map(|account| account.vendor),
        }
    }

    /// Checks in-memory availability without acquiring a lease or advancing pool cursors.
    pub fn health_probe(&self, binding: &GatewayBinding) -> Result<(), GatewayError> {
        let now = Instant::now();
        let records = self.snapshot.read().unwrap_or_else(|p| p.into_inner());
        let health = self.health.read().unwrap_or_else(|p| p.into_inner());
        let quotas = self.quotas.read().unwrap_or_else(|p| p.into_inner());
        let cursor = match binding {
            GatewayBinding::Pool(vendor) => self
                .pool_cursors
                .get(vendor)
                .map(|cursor| cursor.load(Ordering::Relaxed))
                .unwrap_or_default(),
            GatewayBinding::Account(_) => 0,
        };
        let excluded = HashSet::new();
        let context = SelectionContext {
            records: &records,
            health: &health,
            quotas: &quotas,
            now,
            excluded: &excluded,
            mode: LeaseMode::Normal,
        };
        select(&context, binding, cursor)
            .map(|_| ())
            .map_err(|error| gateway_error_for_no_lease(error, binding, &records))
    }

    /// Resolves the canonical default upstream base URL for a `GatewayBinding` by inspecting
    /// the in-RAM records rather than guessing from string prefixes.
    pub fn default_base_url_for_binding(&self, binding: &GatewayBinding) -> &'static str {
        match binding {
            GatewayBinding::Pool(vendor) => vendor.default_base_url(),
            GatewayBinding::Account(account_key) => {
                let guard = self.snapshot.read().unwrap_or_else(|p| p.into_inner());
                guard
                    .accounts
                    .get(account_key)
                    .map(|acc| acc.vendor.default_base_url())
                    .unwrap_or_else(|| GatewayVendor::OpenaiCodex.default_base_url())
            }
        }
    }

    /// Hot-path synchronous lease acquisition from the in-memory records. It performs no SQL or decryption.
    pub(crate) fn acquire_lease(
        &self,
        binding: &GatewayBinding,
    ) -> Result<GatewayLease, GatewayError> {
        self.acquire_lease_excluding(binding, &HashSet::new())
    }

    /// Acquires a lease without selecting an account already tried by this Gateway Call.
    pub(crate) fn acquire_lease_excluding(
        &self,
        binding: &GatewayBinding,
        excluded: &HashSet<String>,
    ) -> Result<GatewayLease, GatewayError> {
        let now = Instant::now();
        let records = self.snapshot.read().unwrap_or_else(|p| p.into_inner());
        let health = self.health.read().unwrap_or_else(|p| p.into_inner());
        let quotas = self.quotas.read().unwrap_or_else(|p| p.into_inner());
        let context = SelectionContext {
            records: &records,
            health: &health,
            quotas: &quotas,
            now,
            excluded,
            mode: LeaseMode::Normal,
        };
        let next_cursor = match binding {
            GatewayBinding::Pool(vendor) => self
                .pool_cursors
                .get(vendor)
                .map(|cursor| cursor.load(Ordering::Relaxed))
                .unwrap_or_default(),
            GatewayBinding::Account(_) => 0,
        };
        select(&context, binding, next_cursor)
            .map_err(|error| gateway_error_for_no_lease(error, binding, &records))?;
        let cursor = match binding {
            GatewayBinding::Pool(vendor) => self
                .pool_cursors
                .get(vendor)
                .map(|cursor| cursor.fetch_add(1, Ordering::Relaxed))
                .unwrap_or_default(),
            GatewayBinding::Account(_) => 0,
        };
        select(&context, binding, cursor)
            .map_err(|error| gateway_error_for_no_lease(error, binding, &records))?
            .lease()
    }

    /// Acquires an account credential for polling even while it is rate-limited. Authentication
    /// failures still block polling; rate-limit cooldown and quota do not.
    pub fn acquire_account_for_polling(
        &self,
        account_key: &str,
    ) -> Result<GatewayLease, GatewayError> {
        let binding = GatewayBinding::Account(account_key.to_owned());
        let now = Instant::now();
        let records = self.snapshot.read().unwrap_or_else(|p| p.into_inner());
        let health = self.health.read().unwrap_or_else(|p| p.into_inner());
        let quotas = self.quotas.read().unwrap_or_else(|p| p.into_inner());
        let excluded = HashSet::new();
        let context = SelectionContext {
            records: &records,
            health: &health,
            quotas: &quotas,
            now,
            excluded: &excluded,
            mode: LeaseMode::Polling,
        };
        select(&context, &binding, 0)
            .map_err(|error| gateway_error_for_no_lease(error, &binding, &records))?
            .lease()
    }

    /// Reports runtime health separately from the database-backed account records.
    pub(crate) fn report_outcome(&self, account_key: &str, outcome: GatewayCallOutcome) {
        let now = Instant::now();
        let records = self.snapshot.read().unwrap_or_else(|p| p.into_inner());
        let Some(account) = records.accounts.get(account_key) else {
            return;
        };
        let mut health = self.health.write().unwrap_or_else(|p| p.into_inner());
        let state = health.entry(account_key.to_owned()).or_default();
        match outcome {
            GatewayCallOutcome::Success => {
                state.cooldown_until = None;
                state.last_used_at = crate::database::unix_seconds();
                state.last_error = None;
            }
            GatewayCallOutcome::RateLimited { retry_after_secs } => {
                let secs = retry_after_secs
                    .unwrap_or(DEFAULT_COOLDOWN_SECS)
                    .clamp(MIN_COOLDOWN_SECS, MAX_COOLDOWN_SECS);
                state.cooldown_until = Some(now + Duration::from_secs(secs));
                state.last_error = Some(format!("rate_limited_cooldown_{secs}s"));
            }
            GatewayCallOutcome::Unauthorized => {
                state.observed_unauthorized = Some(account.credential_fingerprint());
                state.last_error = Some("upstream_unauthorized".to_owned());
            }
        }
    }
}

#[cfg(test)]
mod health_probe_tests {
    use super::*;

    #[test]
    fn provider_health_pool_probe_reads_only_the_snapshot_and_does_not_advance_cursors() {
        let hub = LlmGatewayHub::new(None, Arc::new(crate::database::secrets::EnvSecretResolver));
        let vendor = GatewayVendor::OpenaiCodex;
        assert_eq!(
            hub.health_probe(&GatewayBinding::Pool(vendor)),
            Err(GatewayError::PoolExhausted)
        );
        assert_eq!(
            hub.pool_cursors
                .get(&vendor)
                .unwrap()
                .load(Ordering::Relaxed),
            0
        );
    }
}
