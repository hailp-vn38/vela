use std::{
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{
    config::SecretString,
    database::{secrets::SecretResolver, unix_seconds},
    providers::llm::LlmError,
};

use super::{
    types::{
        GatewayAccountQuota, GatewayAccountStatus, GatewayBinding, GatewayCallOutcome,
        GatewayError, GatewayLease, GatewayVendor,
    },
    vendors::{ExchangedOAuthAccount, OAuthVendorDriver},
};

const DEFAULT_COOLDOWN_SECS: u64 = 60;
const MIN_COOLDOWN_SECS: u64 = 15;
const MAX_COOLDOWN_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub(crate) struct LoadedGatewayAccount {
    pub account_key: String,
    pub vendor: GatewayVendor,
    pub label: String,
    pub account_email: Option<String>,
    pub credential_json: String,
    pub bundle: Option<super::types::OAuthTokenBundle>,
    pub extra_headers: Vec<(String, String)>,
    pub expires_at: Option<i64>,
    pub enabled: bool,
    pub priority: i64,
    pub status: GatewayAccountStatus,
    pub last_error: Option<String>,
    pub last_refreshed_at: Option<i64>,
    pub last_used_at: Option<i64>,
}

impl LoadedGatewayAccount {
    pub fn credential_fingerprint(&self) -> CredentialFingerprint {
        let bundle = self.bundle.as_ref();
        let refresh_token = bundle.and_then(|bundle| bundle.refresh_token.as_deref());
        let upstream_token = bundle.and_then(|bundle| bundle.upstream_oauth_token.as_deref());
        let account_context_id = bundle.and_then(|bundle| bundle.account_context_id.as_deref());
        let access_token = bundle.map(|bundle| bundle.access_token.as_str());
        let input = serde_json::to_vec(&(
            access_token,
            refresh_token,
            upstream_token,
            account_context_id,
        ))
        .expect("OAuth credential tuple serializes");
        CredentialFingerprint(Sha256::digest(input).into())
    }

    pub fn lease(&self) -> Result<GatewayLease, GatewayError> {
        let bundle = self
            .bundle
            .as_ref()
            .ok_or(GatewayError::AccountReauthRequired)?;
        Ok(GatewayLease {
            account_key: self.account_key.clone(),
            vendor: self.vendor,
            access_token: SecretString::new(bundle.access_token.clone()),
            base_url: self.vendor.default_base_url().to_owned(),
            extra_headers: self.extra_headers.clone(),
            account_context_id: bundle.account_context_id.clone(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CredentialFingerprint([u8; 32]);

#[derive(Debug, Clone, Default)]
pub(crate) struct AccountHealth {
    pub cooldown_until: Option<Instant>,
    pub observed_unauthorized: Option<CredentialFingerprint>,
    pub last_error: Option<String>,
    pub last_used_at: Option<i64>,
}

impl AccountHealth {
    pub fn cooldown_remaining_secs(&self, now: Instant) -> u64 {
        self.cooldown_until
            .and_then(|until| until.checked_duration_since(now))
            .map(|d| d.as_secs().max(1))
            .unwrap_or(0)
    }

    pub fn needs_reauth(&self, account: &LoadedGatewayAccount) -> bool {
        self.observed_unauthorized
            .is_some_and(|fingerprint| fingerprint == account.credential_fingerprint())
    }
}

#[derive(Debug, Default, Clone)]
pub struct GatewayRecords {
    pub(crate) accounts: BTreeMap<String, LoadedGatewayAccount>,
    pub(crate) ordered_keys_by_vendor: BTreeMap<GatewayVendor, Vec<String>>,
}

impl GatewayRecords {
    pub(crate) fn rebuild_vendor_index(&mut self) {
        self.ordered_keys_by_vendor.clear();
        for vendor in GatewayVendor::ALL {
            let mut list: Vec<&LoadedGatewayAccount> = self
                .accounts
                .values()
                .filter(|account| account.vendor == vendor)
                .collect();
            list.sort_by(|a, b| {
                a.priority
                    .cmp(&b.priority)
                    .then_with(|| a.account_key.cmp(&b.account_key))
            });
            self.ordered_keys_by_vendor.insert(
                vendor,
                list.into_iter()
                    .map(|account| account.account_key.clone())
                    .collect(),
            );
        }
    }
}

/// In-memory Gateway Lease data plane. `LlmGatewayHub` owns the control plane and shares this
/// exact instance with providers, probes, and polling callers.
pub struct GatewayLeases {
    pub(crate) pool: Option<SqlitePool>,
    pub(crate) secret_resolver: Arc<dyn SecretResolver>,
    pub(crate) drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>>,
    pub(crate) records: RwLock<GatewayRecords>,
    pub(crate) health: RwLock<HashMap<String, AccountHealth>>,
    pub(crate) quotas: RwLock<HashMap<String, GatewayAccountQuota>>,
    pub(crate) refresh_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub(crate) pool_cursors: BTreeMap<GatewayVendor, AtomicUsize>,
}

impl std::fmt::Debug for GatewayLeases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayLeases")
            .field("has_pool", &self.pool.is_some())
            .finish_non_exhaustive()
    }
}

impl GatewayLeases {
    pub(crate) fn new(
        pool: Option<SqlitePool>,
        secret_resolver: Arc<dyn SecretResolver>,
        drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>>,
    ) -> Self {
        let pool_cursors = GatewayVendor::ALL
            .into_iter()
            .map(|vendor| (vendor, AtomicUsize::new(0)))
            .collect();
        Self {
            pool,
            secret_resolver,
            drivers,
            records: RwLock::new(GatewayRecords::default()),
            health: RwLock::new(HashMap::new()),
            quotas: RwLock::new(HashMap::new()),
            refresh_locks: Mutex::new(HashMap::new()),
            pool_cursors,
        }
    }

    pub(crate) fn refresh_lock_for(&self, account_key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut guard = self.refresh_locks.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .entry(account_key.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub fn replace_records(&self, mut next: GatewayRecords) {
        next.rebuild_vendor_index();
        let mut records = self.records.write().unwrap_or_else(|p| p.into_inner());
        let mut health = self.health.write().unwrap_or_else(|p| p.into_inner());
        health.retain(|key, state| {
            let Some(record) = next.accounts.get(key) else {
                return false;
            };
            if state
                .observed_unauthorized
                .is_some_and(|fingerprint| fingerprint != record.credential_fingerprint())
            {
                state.observed_unauthorized = None;
                if state.last_error.as_deref() == Some("upstream_unauthorized") {
                    state.last_error = None;
                }
            }
            true
        });
        *records = next;
    }

    pub fn vendor_of(&self, binding: &GatewayBinding) -> Option<GatewayVendor> {
        match binding {
            GatewayBinding::Pool(vendor) => Some(*vendor),
            GatewayBinding::Account(account_key) => self
                .records
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .accounts
                .get(account_key)
                .map(|account| account.vendor),
        }
    }

    pub fn probe(&self, binding: &GatewayBinding) -> Result<(), NoLease> {
        self.select(binding, &HashSet::new(), LeaseMode::Normal, false)
            .map(|_| ())
    }

    /// Pins one account for a durable session. It deliberately ignores quota/rate-limit cooldown,
    /// while still refusing disabled or reauthentication-required credentials.
    pub fn pin(&self, account_key: &str) -> Result<GatewayLease, NoLease> {
        self.select(
            &GatewayBinding::Account(account_key.to_owned()),
            &HashSet::new(),
            LeaseMode::Polling,
            false,
        )
        .and_then(|record| record.lease().map_err(|_| NoLease::NeedsReauth))
    }

    fn select(
        &self,
        binding: &GatewayBinding,
        excluded: &HashSet<String>,
        mode: LeaseMode,
        advance: bool,
    ) -> Result<LoadedGatewayAccount, NoLease> {
        let now = Instant::now();
        let records = self.records.read().unwrap_or_else(|p| p.into_inner());
        let health = self.health.read().unwrap_or_else(|p| p.into_inner());
        let quotas = self.quotas.read().unwrap_or_else(|p| p.into_inner());
        let cursor = match binding {
            GatewayBinding::Pool(vendor) => self
                .pool_cursors
                .get(vendor)
                .map(|cursor| {
                    if advance {
                        cursor.fetch_add(1, Ordering::Relaxed)
                    } else {
                        cursor.load(Ordering::Relaxed)
                    }
                })
                .unwrap_or_default(),
            GatewayBinding::Account(_) => 0,
        };
        let context = SelectionContext {
            records: &records,
            health: &health,
            quotas: &quotas,
            binding,
            cursor,
            now,
            excluded,
            mode,
        };
        select(&context).cloned()
    }

    pub(in crate::services::llm_gateway) fn acquire_lease(
        &self,
        binding: &GatewayBinding,
    ) -> Result<GatewayLease, NoLease> {
        self.select(binding, &HashSet::new(), LeaseMode::Normal, true)
            .and_then(|record| record.lease().map_err(|_| NoLease::NeedsReauth))
    }

    pub(crate) fn acquire_lease_excluding(
        &self,
        binding: &GatewayBinding,
        excluded: &HashSet<String>,
    ) -> Result<GatewayLease, NoLease> {
        self.select(binding, excluded, LeaseMode::Normal, true)
            .and_then(|record| record.lease().map_err(|_| NoLease::NeedsReauth))
    }

    pub(in crate::services::llm_gateway) fn report_outcome(
        &self,
        account_key: &str,
        outcome: GatewayCallOutcome,
    ) {
        let now = Instant::now();
        let records = self.records.read().unwrap_or_else(|p| p.into_inner());
        let Some(account) = records.accounts.get(account_key) else {
            return;
        };
        let mut health = self.health.write().unwrap_or_else(|p| p.into_inner());
        let state = health.entry(account_key.to_owned()).or_default();
        match outcome {
            GatewayCallOutcome::Success => {
                state.cooldown_until = None;
                state.last_used_at = unix_seconds();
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

    pub(crate) fn acquire_account_for_polling(
        &self,
        account_key: &str,
    ) -> Result<GatewayLease, GatewayError> {
        self.pin(account_key).map_err(|error| match error {
            NoLease::CoolingDown => GatewayError::AccountCoolingDown,
            NoLease::NeedsReauth => GatewayError::AccountReauthRequired,
            NoLease::Unavailable => GatewayError::AccountNotFound,
        })
    }

    pub(crate) fn driver_for(
        &self,
        vendor: GatewayVendor,
    ) -> Result<&Arc<dyn OAuthVendorDriver>, GatewayError> {
        self.drivers
            .get(&vendor)
            .ok_or_else(|| GatewayError::OAuthExchangeFailed("driver_missing".to_owned()))
    }

    pub(in crate::services::llm_gateway) async fn try_refresh_on_unauthorized(
        &self,
        account_key: &str,
        rejected_token: &str,
    ) -> Option<GatewayLease> {
        let lock = self.refresh_lock_for(account_key);
        let _single_flight = lock.lock().await;
        let (vendor, current_bundle) = {
            let records = self.records.read().unwrap_or_else(|p| p.into_inner());
            let account = records.accounts.get(account_key)?;
            let bundle = account.bundle.clone()?;
            if bundle.access_token != rejected_token {
                drop(records);
                return self
                    .acquire_lease(&GatewayBinding::Account(account_key.to_owned()))
                    .ok();
            }
            if bundle.refresh_token.is_none() && bundle.upstream_oauth_token.is_none() {
                return None;
            }
            (account.vendor, bundle)
        };
        let driver = self.driver_for(vendor).ok()?;
        match driver.refresh_token(&current_bundle).await {
            Ok(exchanged) => {
                self.persist_refreshed_bundle(account_key, vendor, exchanged)
                    .await
                    .ok()?;
                self.acquire_lease(&GatewayBinding::Account(account_key.to_owned()))
                    .ok()
            }
            Err(error) => {
                self.record_refresh_failure(account_key, driver.as_ref(), &error)
                    .await;
                None
            }
        }
    }

    /// Single owner of persisting a refreshed credential: SQLite row, in-memory record and the
    /// health reset. Management refresh, proactive refresh, runtime credentials and call-time
    /// refresh all go through here.
    pub(in crate::services::llm_gateway) async fn persist_refreshed_bundle(
        &self,
        account_key: &str,
        vendor: GatewayVendor,
        exchanged: ExchangedOAuthAccount,
    ) -> Result<(), GatewayError> {
        let credential_json = exchanged
            .bundle
            .seal(self.secret_resolver.as_ref(), account_key)?;
        let now_epoch = unix_seconds().unwrap_or(0);
        let extra_headers = self
            .drivers
            .get(&vendor)
            .map(|driver| driver.extra_headers_for(&exchanged.bundle))
            .unwrap_or_default();
        if let Some(pool) = &self.pool {
            sqlx::query(
                "UPDATE llm_gateway_accounts \
                 SET credential_json = ?, account_email = COALESCE(?, account_email), \
                     expires_at = ?, status = CASE WHEN enabled = 0 THEN 'disabled' ELSE 'active' END, \
                     last_error = NULL, last_refreshed_at = ?, updated_at = ? \
                 WHERE account_key = ?",
            )
            .bind(&credential_json)
            .bind(&exchanged.account_email)
            .bind(exchanged.expires_at)
            .bind(now_epoch)
            .bind(now_epoch)
            .bind(account_key)
            .execute(pool)
            .await
            .map_err(|_| GatewayError::DatabaseUnavailable)?;
        }
        let updated = {
            let mut records = self.records.write().unwrap_or_else(|p| p.into_inner());
            if let Some(account) = records.accounts.get_mut(account_key) {
                account.credential_json = credential_json;
                account.bundle = Some(exchanged.bundle);
                account.extra_headers = extra_headers;
                if exchanged.account_email.is_some() {
                    account.account_email = exchanged.account_email;
                }
                account.expires_at = exchanged.expires_at;
                account.status = if account.enabled {
                    GatewayAccountStatus::Active
                } else {
                    GatewayAccountStatus::Disabled
                };
                account.last_error = None;
                account.last_refreshed_at = Some(now_epoch);
                true
            } else {
                false
            }
        };
        if updated {
            let mut health = self.health.write().unwrap_or_else(|p| p.into_inner());
            let state = health.entry(account_key.to_owned()).or_default();
            state.cooldown_until = None;
            state.observed_unauthorized = None;
            state.last_error = None;
        }
        Ok(())
    }

    pub(in crate::services::llm_gateway) async fn record_refresh_failure(
        &self,
        account_key: &str,
        driver: &dyn OAuthVendorDriver,
        error: &GatewayError,
    ) {
        if driver.is_transient_refresh_error(error) {
            self.mark_account_transient_refresh_cooldown(account_key, error.code());
        } else {
            self.mark_account_reauth_required(account_key, error.code())
                .await;
        }
    }

    pub(in crate::services::llm_gateway) fn mark_account_transient_refresh_cooldown(
        &self,
        account_key: &str,
        error_code: &str,
    ) {
        if !self
            .records
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .accounts
            .contains_key(account_key)
        {
            return;
        }
        let mut health = self.health.write().unwrap_or_else(|p| p.into_inner());
        let state = health.entry(account_key.to_owned()).or_default();
        state.cooldown_until = Some(Instant::now() + Duration::from_secs(DEFAULT_COOLDOWN_SECS));
        state.last_error = Some(error_code.to_owned());
    }

    pub(in crate::services::llm_gateway) async fn mark_account_reauth_required(
        &self,
        account_key: &str,
        error_code: &str,
    ) {
        let now = unix_seconds().unwrap_or(0);
        if let Some(pool) = &self.pool {
            let _ = sqlx::query(
                "UPDATE llm_gateway_accounts SET status = 'reauth_required', last_error = ?, updated_at = ? WHERE account_key = ?",
            )
            .bind(error_code)
            .bind(now)
            .bind(account_key)
            .execute(pool)
            .await;
        }
        if let Some(account) = self
            .records
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .accounts
            .get_mut(account_key)
        {
            account.status = GatewayAccountStatus::ReauthRequired;
            account.last_error = Some(error_code.to_owned());
        }
    }

    pub async fn run<T, F, Fut>(
        &self,
        binding: &GatewayBinding,
        attempt: F,
    ) -> Result<GatewayCallOk<T>, GatewayCallError>
    where
        F: FnMut(GatewayLease) -> Fut,
        Fut: Future<Output = Result<T, AttemptFailure>>,
    {
        let lease = self.acquire_lease(binding).map_err(no_lease_error)?;
        self.run_from_lease(binding, lease, attempt).await
    }

    /// Runs one committed durable operation on the account already pinned by its session.
    ///
    /// Pinning bypasses quota cooldown while still refusing disabled or reauthentication-required
    /// accounts. The attempt uses the same result reporting and committed-attempt policy as
    /// `run`; account bindings never refresh or fail over after the durable operation begins.
    pub(crate) async fn run_pinned<T, F, Fut>(
        &self,
        account_key: &str,
        attempt: F,
    ) -> Result<GatewayCallOk<T>, GatewayCallError>
    where
        F: FnMut(GatewayLease) -> Fut,
        Fut: Future<Output = Result<T, AttemptFailure>>,
    {
        let binding = GatewayBinding::Account(account_key.to_owned());
        let lease = self.pin(account_key).map_err(no_lease_error)?;
        self.run_from_lease(&binding, lease, attempt).await
    }

    async fn run_from_lease<T, F, Fut>(
        &self,
        binding: &GatewayBinding,
        mut lease: GatewayLease,
        mut attempt: F,
    ) -> Result<GatewayCallOk<T>, GatewayCallError>
    where
        F: FnMut(GatewayLease) -> Fut,
        Fut: Future<Output = Result<T, AttemptFailure>>,
    {
        let is_pool = matches!(binding, GatewayBinding::Pool(_));
        let max_attempts = if is_pool {
            crate::providers::llm::gateway::MAX_POOL_FAILOVER_ATTEMPTS
        } else {
            1
        };
        let mut excluded = HashSet::new();
        for attempt_index in 0..max_attempts {
            let account_key = lease.account_key.clone();
            let rejected_token = lease.access_token.expose().to_owned();
            excluded.insert(account_key.clone());
            let mut result = attempt(lease.clone()).await;
            if let Err(failure) = &result
                && failure.kind == FailureKind::Unauthorized
                && !failure.committed
                && let Some(refreshed) = self
                    .try_refresh_on_unauthorized(&account_key, &rejected_token)
                    .await
            {
                result = attempt(refreshed.clone()).await;
                lease = refreshed;
            }
            match result {
                Ok(value) => {
                    self.report_outcome(&lease.account_key, GatewayCallOutcome::Success);
                    return Ok(GatewayCallOk {
                        value,
                        account_key: lease.account_key,
                    });
                }
                Err(failure) => {
                    match failure.kind {
                        FailureKind::RateLimited { retry_after_secs } => self.report_outcome(
                            &account_key,
                            GatewayCallOutcome::RateLimited { retry_after_secs },
                        ),
                        FailureKind::Unauthorized => {
                            self.report_outcome(&account_key, GatewayCallOutcome::Unauthorized)
                        }
                        FailureKind::Transient | FailureKind::Rejected | FailureKind::Fatal => {}
                    }
                    let failover = is_pool
                        && attempt_index + 1 < max_attempts
                        && !failure.committed
                        && matches!(
                            failure.kind,
                            FailureKind::RateLimited { .. }
                                | FailureKind::Unauthorized
                                | FailureKind::Transient
                                | FailureKind::Rejected
                        );
                    if failover && let Ok(next) = self.acquire_lease_excluding(binding, &excluded) {
                        lease = next;
                        continue;
                    }
                    return Err(GatewayCallError {
                        kind: GatewayCallErrorKind::Attempt(failure.kind),
                        account_key: Some(account_key),
                        detail: failure.detail,
                    });
                }
            }
        }
        unreachable!("run acquires a lease before entering the attempt loop")
    }
}

fn no_lease_error(error: NoLease) -> GatewayCallError {
    GatewayCallError {
        kind: GatewayCallErrorKind::NoLease(error),
        account_key: None,
        detail: None,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LeaseMode {
    Normal,
    Polling,
}

pub(crate) struct SelectionContext<'a> {
    pub records: &'a GatewayRecords,
    pub health: &'a HashMap<String, AccountHealth>,
    pub quotas: &'a HashMap<String, GatewayAccountQuota>,
    pub binding: &'a GatewayBinding,
    pub cursor: usize,
    pub now: Instant,
    pub excluded: &'a HashSet<String>,
    pub mode: LeaseMode,
}

fn select<'a>(context: &SelectionContext<'a>) -> Result<&'a LoadedGatewayAccount, NoLease> {
    let is_ready = |account: &&LoadedGatewayAccount| {
        if context.excluded.contains(&account.account_key)
            || !account.enabled
            || account.status != GatewayAccountStatus::Active
            || account.bundle.is_none()
        {
            return false;
        }
        let health = context.health.get(&account.account_key);
        if health.is_some_and(|state| state.needs_reauth(account)) {
            return false;
        }
        matches!(context.mode, LeaseMode::Polling)
            || health.is_none_or(|state| state.cooldown_remaining_secs(context.now) == 0)
    };
    match context.binding {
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
            Ok(ready[context.cursor % ready.len()])
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    RateLimited { retry_after_secs: Option<u64> },
    Unauthorized,
    Transient,
    Rejected,
    Fatal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptFailure {
    pub kind: FailureKind,
    pub committed: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLease {
    CoolingDown,
    NeedsReauth,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayCallErrorKind {
    NoLease(NoLease),
    Attempt(FailureKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallError {
    pub kind: GatewayCallErrorKind,
    pub account_key: Option<String>,
    pub detail: Option<String>,
}

impl GatewayCallError {
    pub fn into_llm_error(self) -> LlmError {
        match self.kind {
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => LlmError::RateLimited {
                retry_after_secs: None,
            },
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
            | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => LlmError::Unauthorized,
            GatewayCallErrorKind::NoLease(NoLease::Unavailable)
            | GatewayCallErrorKind::Attempt(FailureKind::Rejected) => LlmError::Rejected,
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            GatewayCallErrorKind::Attempt(FailureKind::Transient) => LlmError::Transient,
            GatewayCallErrorKind::Attempt(FailureKind::Fatal) => LlmError::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallOk<T> {
    pub value: T,
    pub account_key: String,
}
