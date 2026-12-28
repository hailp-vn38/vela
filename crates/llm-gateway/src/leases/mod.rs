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

use crate::clock::unix_seconds;
use secrets::secrets::{SecretResolver, SecretString};

use super::{
    types::{
        GatewayAccountQuota, GatewayAccountStatus, GatewayBinding, GatewayCallOutcome,
        GatewayError, GatewayLease, GatewayVendor,
    },
    vendors::{ExchangedOAuthAccount, OAuthVendorDriver},
};

const MAX_POOL_FAILOVER_ATTEMPTS: usize = 4;
const DEFAULT_COOLDOWN_SECS: u64 = 60;
const MIN_COOLDOWN_SECS: u64 = 15;
const MAX_COOLDOWN_SECS: u64 = 600;
const PERSIST_ATTEMPTS: u32 = 4;
const PERSIST_RETRY_DELAY: Duration = Duration::from_millis(250);

/// What a rejected access token led to.
pub(crate) enum CallRefresh {
    Refreshed(GatewayLease),
    /// Nothing to refresh with: the rejection stands and the account needs a login.
    Impossible,
    /// The refresh did not give a usable lease. It already recorded why, and that reason decides
    /// whether the account heals itself, so the rejection must not overwrite it.
    Failed,
}

#[derive(Debug, Clone)]
pub struct LoadedGatewayAccount {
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
    pub(crate) fn credential_fingerprint(&self) -> CredentialFingerprint {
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
    pub accounts: BTreeMap<String, LoadedGatewayAccount>,
    pub(crate) ordered_keys_by_vendor: BTreeMap<GatewayVendor, Vec<String>>,
}

impl GatewayRecords {
    pub fn rebuild_vendor_index(&mut self) {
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

    /// Replaces the account records. Test seams of `vela-server` swap accounts through it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn replace_records(&self, next: GatewayRecords) {
        self.install_records(next);
    }

    /// A copy of the account records, for test seams.
    #[cfg(any(test, feature = "test-support"))]
    pub fn records_snapshot(&self) -> GatewayRecords {
        self.records
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Installs a fresh account snapshot, as the hub does on every reload.
    pub(crate) fn install_records(&self, mut next: GatewayRecords) {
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

    /// The `llm_gateway_models` catalog of this pool. Every read fails when the hub has no database.
    pub fn models(&self) -> crate::GatewayModels {
        crate::GatewayModels::new(self.pool.clone())
    }

    pub fn probe(&self, binding: &GatewayBinding) -> Result<(), NoLease> {
        self.select(binding, &HashSet::new(), false).map(|_| ())
    }

    fn select(
        &self,
        binding: &GatewayBinding,
        excluded: &HashSet<String>,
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
        };
        select(&context).cloned()
    }

    pub(crate) fn acquire_lease(&self, binding: &GatewayBinding) -> Result<GatewayLease, NoLease> {
        self.select(binding, &HashSet::new(), true)
            .and_then(|record| record.lease().map_err(|_| NoLease::NeedsReauth))
    }

    pub(crate) fn acquire_lease_excluding(
        &self,
        binding: &GatewayBinding,
        excluded: &HashSet<String>,
    ) -> Result<GatewayLease, NoLease> {
        self.select(binding, excluded, true)
            .and_then(|record| record.lease().map_err(|_| NoLease::NeedsReauth))
    }

    /// Whether a call on `binding` can still move to an account outside `tried`.
    pub(crate) fn has_account_besides(
        &self,
        binding: &GatewayBinding,
        tried: &HashSet<String>,
    ) -> bool {
        matches!(binding, GatewayBinding::Pool(_)) && self.select(binding, tried, false).is_ok()
    }

    pub(crate) fn report_outcome(&self, account_key: &str, outcome: GatewayCallOutcome) {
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

    pub(crate) fn driver_for(
        &self,
        vendor: GatewayVendor,
    ) -> Result<&Arc<dyn OAuthVendorDriver>, GatewayError> {
        self.drivers
            .get(&vendor)
            .ok_or_else(|| GatewayError::OAuthExchangeFailed("driver_missing".to_owned()))
    }

    pub(crate) async fn try_refresh_on_unauthorized(
        self: &Arc<Self>,
        account_key: &str,
        rejected_token: &str,
    ) -> CallRefresh {
        let guard = self.refresh_lock_for(account_key).lock_owned().await;
        let (vendor, current_bundle) = {
            let records = self.records.read().unwrap_or_else(|p| p.into_inner());
            let Some((vendor, bundle)) = records
                .accounts
                .get(account_key)
                .and_then(|account| Some((account.vendor, account.bundle.clone()?)))
            else {
                return CallRefresh::Impossible;
            };
            if bundle.access_token != rejected_token {
                drop(records);
                return self.lease_after_refresh(account_key);
            }
            if bundle.refresh_token.is_none() && bundle.upstream_oauth_token.is_none() {
                return CallRefresh::Impossible;
            }
            // The caller ahead in the queue may have just failed with this same token.
            let refused = records
                .accounts
                .get(account_key)
                .is_some_and(|account| account.status == GatewayAccountStatus::ReauthRequired);
            let health = self.health.read().unwrap_or_else(|p| p.into_inner());
            let cooling = health
                .get(account_key)
                .and_then(|state| state.cooldown_until)
                .is_some_and(|until| until > Instant::now());
            if refused || cooling {
                return CallRefresh::Failed;
            }
            (vendor, bundle)
        };
        match self
            .refresh_credential(account_key, vendor, current_bundle, guard)
            .await
        {
            Ok(()) => self.lease_after_refresh(account_key),
            Err(_) => CallRefresh::Failed,
        }
    }

    fn lease_after_refresh(&self, account_key: &str) -> CallRefresh {
        self.acquire_lease(&GatewayBinding::Account(account_key.to_owned()))
            .map_or(CallRefresh::Failed, CallRefresh::Refreshed)
    }

    /// Exchanges the refresh token and stores the result. The vendor may rotate the refresh token,
    /// so this runs in its own task: a caller that goes away (barge-in, closed HTTP request) must
    /// not drop the new token between the exchange and SQLite. `guard` keeps it single-flight.
    pub(crate) async fn refresh_credential(
        self: &Arc<Self>,
        account_key: &str,
        vendor: GatewayVendor,
        bundle: super::types::OAuthTokenBundle,
        guard: tokio::sync::OwnedMutexGuard<()>,
    ) -> Result<(), GatewayError> {
        let driver = Arc::clone(self.driver_for(vendor)?);
        let leases = Arc::clone(self);
        let account_key = account_key.to_owned();
        tokio::spawn(async move {
            let _single_flight = guard;
            match driver.refresh_token(&bundle).await {
                Ok(exchanged) => {
                    leases
                        .persist_refreshed_bundle(&account_key, vendor, exchanged)
                        .await
                }
                Err(error) => {
                    leases
                        .record_refresh_failure(&account_key, driver.as_ref(), &error)
                        .await;
                    Err(error)
                }
            }
        })
        .await
        .unwrap_or_else(|_| {
            Err(GatewayError::OAuthExchangeFailed(
                "refresh_task_failed".to_owned(),
            ))
        })
    }

    /// Single owner of persisting a refreshed credential: SQLite row, in-memory record and the
    /// health reset. Management refresh, proactive refresh, runtime credentials and call-time
    /// refresh all go through here.
    pub(crate) async fn persist_refreshed_bundle(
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
        let updated = {
            let mut records = self.records.write().unwrap_or_else(|p| p.into_inner());
            if let Some(account) = records.accounts.get_mut(account_key) {
                account.credential_json = credential_json.clone();
                account.bundle = Some(exchanged.bundle);
                account.extra_headers = extra_headers;
                if exchanged.account_email.is_some() {
                    account.account_email = exchanged.account_email.clone();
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
        // Memory already holds the new credential, so calls keep working while SQLite is busy.
        if let Some(pool) = &self.pool {
            let mut attempt = 1;
            while let Err(error) = crate::store::accounts::store_refreshed_credential(
                pool,
                account_key,
                crate::store::accounts::RefreshedCredential {
                    credential_json: &credential_json,
                    account_email: &exchanged.account_email,
                    expires_at: exchanged.expires_at,
                    now: now_epoch,
                },
            )
            .await
            {
                if attempt == PERSIST_ATTEMPTS {
                    tracing::error!(
                        account_key,
                        %error,
                        "refreshed gateway credential is only in memory; the account may need a new login after a restart"
                    );
                    break;
                }
                tokio::time::sleep(PERSIST_RETRY_DELAY * attempt).await;
                attempt += 1;
            }
        }
        Ok(())
    }

    pub(crate) async fn record_refresh_failure(
        &self,
        account_key: &str,
        driver: &dyn OAuthVendorDriver,
        error: &GatewayError,
    ) {
        let transient = driver.is_transient_refresh_error(error);
        tracing::warn!(
            account_key,
            code = error.code(),
            transient,
            "gateway credential refresh failed"
        );
        if transient {
            self.mark_account_transient_refresh_cooldown(account_key, error.code());
        } else {
            self.mark_account_reauth_required(account_key, error.code())
                .await;
        }
    }

    pub(crate) fn mark_account_transient_refresh_cooldown(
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

    pub(crate) async fn mark_account_reauth_required(&self, account_key: &str, error_code: &str) {
        let now = unix_seconds().unwrap_or(0);
        if let Some(pool) = &self.pool {
            let _ =
                crate::store::accounts::mark_reauth_required(pool, account_key, error_code, now)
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
        self: &Arc<Self>,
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

    async fn run_from_lease<T, F, Fut>(
        self: &Arc<Self>,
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
            MAX_POOL_FAILOVER_ATTEMPTS
        } else {
            1
        };
        let mut excluded = HashSet::new();
        for attempt_index in 0..max_attempts {
            let account_key = lease.account_key.clone();
            let rejected_token = lease.access_token.expose().to_owned();
            excluded.insert(account_key.clone());
            let mut result = attempt(lease.clone()).await;
            let mut rejection_stands = true;
            if let Err(failure) = &result
                && failure.kind == FailureKind::Unauthorized
                && !failure.committed
            {
                match self
                    .try_refresh_on_unauthorized(&account_key, &rejected_token)
                    .await
                {
                    CallRefresh::Refreshed(refreshed) => {
                        result = attempt(refreshed.clone()).await;
                        lease = refreshed;
                    }
                    CallRefresh::Impossible => {}
                    CallRefresh::Failed => rejection_stands = false,
                }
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
                        FailureKind::Unauthorized if rejection_stands => {
                            self.report_outcome(&account_key, GatewayCallOutcome::Unauthorized)
                        }
                        FailureKind::Unauthorized
                        | FailureKind::Transient
                        | FailureKind::Rejected
                        | FailureKind::Fatal => {}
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

pub(crate) struct SelectionContext<'a> {
    pub records: &'a GatewayRecords,
    pub health: &'a HashMap<String, AccountHealth>,
    pub quotas: &'a HashMap<String, GatewayAccountQuota>,
    pub binding: &'a GatewayBinding,
    pub cursor: usize,
    pub now: Instant,
    pub excluded: &'a HashSet<String>,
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
        health.is_none_or(|state| state.cooldown_remaining_secs(context.now) == 0)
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
            if let Some(retry_after_secs) = context
                .health
                .get(account_key)
                .map(|state| state.cooldown_remaining_secs(context.now))
                .filter(|secs| *secs > 0)
            {
                return Err(NoLease::CoolingDown {
                    retry_after_secs: Some(retry_after_secs),
                });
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
                let shortest_cooldown = accounts
                    .iter()
                    .filter(|account| {
                        account.status == GatewayAccountStatus::Active
                            && account.bundle.is_some()
                            && !context
                                .health
                                .get(&account.account_key)
                                .is_some_and(|state| state.needs_reauth(account))
                    })
                    .filter_map(|account| context.health.get(&account.account_key))
                    .map(|state| state.cooldown_remaining_secs(context.now))
                    .filter(|secs| *secs > 0)
                    .min();
                if let Some(retry_after_secs) = shortest_cooldown {
                    return Err(NoLease::CoolingDown {
                        retry_after_secs: Some(retry_after_secs),
                    });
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
    /// Every account that could serve the binding is cooling down. `retry_after_secs` is the
    /// shortest remaining cooldown among them.
    CoolingDown {
        retry_after_secs: Option<u64>,
    },
    NeedsReauth,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayCallErrorKind {
    NoLease(NoLease),
    Attempt(FailureKind),
    /// The catalog does not serve the model (missing, disabled or unreadable), so no account was
    /// leased and no upstream call was made (G5).
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallError {
    pub kind: GatewayCallErrorKind,
    pub account_key: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallOk<T> {
    pub value: T,
    pub account_key: String,
}
