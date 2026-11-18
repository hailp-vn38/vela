use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, OnceLock, RwLock},
    time::{Duration, Instant},
};

use serde_json::Value;
use sqlx::SqlitePool;
use tokio_util::sync::CancellationToken;

use crate::database::{
    credentials,
    secrets::{EnvSecretResolver, SecretResolver},
    unix_seconds,
};

use super::{
    oauth_flow::{
        OAUTH_SESSION_TTL, OAuthLoginSession, OAuthSessionFlowState, generate_pkce_pair,
        generate_state_token, parse_oauth_callback_submission,
    },
    types::{
        CreatePoolModelRequest, GatewayAccountQuota, GatewayAccountStatus, GatewayAccountView,
        GatewayBinding, GatewayBoundProviderRef, GatewayError, GatewayLease, GatewayPoolDetailView,
        GatewayPoolModelView, GatewayVendor, GatewayVendorInfo, ImportCookieAccountRequest,
        OAuthCallbackSubmission, OAuthLoginChallenge, OAuthLoginMode, OAuthPollStatus,
        OAuthTokenBundle, StartOAuthLoginRequest, UpdateGatewayAccountPatch, UpdatePoolModelPatch,
        valid_account_key,
    },
    vendors::{
        DevicePollOutcome, ExchangedOAuthAccount, OAuthVendorDriver, default_vendor_drivers,
    },
};

const DEFAULT_COOLDOWN_SECS: u64 = 60;
const QUOTA_CACHE_TTL_SECS: i64 = 60;
const MAX_PASTED_COOKIES_BYTES: usize = 256 * 1024;

pub(crate) use super::leases::{AccountHealth, GatewayRecords, LoadedGatewayAccount};

pub struct LlmGatewayHub {
    pool: Option<SqlitePool>,
    secret_resolver: Arc<dyn SecretResolver>,
    drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>>,
    leases: Arc<super::leases::GatewayLeases>,
    sessions: Mutex<HashMap<String, OAuthLoginSession>>,
}

impl std::fmt::Debug for LlmGatewayHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmGatewayHub")
            .field("has_pool", &self.pool.is_some())
            .finish()
    }
}

impl LlmGatewayHub {
    pub fn new(pool: Option<SqlitePool>, secret_resolver: Arc<dyn SecretResolver>) -> Self {
        Self::with_drivers(pool, secret_resolver, default_vendor_drivers())
    }

    pub fn with_drivers(
        pool: Option<SqlitePool>,
        secret_resolver: Arc<dyn SecretResolver>,
        drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>>,
    ) -> Self {
        let leases = Arc::new(super::leases::GatewayLeases::new(
            pool.clone(),
            secret_resolver.clone(),
            drivers.clone(),
        ));
        Self {
            pool,
            secret_resolver,
            drivers,
            leases,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn driver_for(
        &self,
        vendor: GatewayVendor,
    ) -> Result<&Arc<dyn OAuthVendorDriver>, GatewayError> {
        self.drivers
            .get(&vendor)
            .ok_or_else(|| GatewayError::OAuthExchangeFailed("driver_missing".to_owned()))
    }

    pub(crate) fn refresh_lock_for(&self, account_key: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.leases.refresh_lock_for(account_key)
    }

    /// Reloads the in-RAM `GatewayRuntimeSnapshot` from SQLite `llm_gateway_accounts`,
    /// decrypting `credential_json` out-of-band so hot-path `acquire_lease` performs zero SQL/decryption.
    pub async fn reload_snapshot(&self) -> Result<(), GatewayError> {
        let Some(pool) = &self.pool else {
            return Ok(());
        };

        type RowTuple = (
            String,
            String,
            String,
            Option<String>,
            String,
            Option<i64>,
            i64,
            i64,
            String,
            Option<String>,
            Option<i64>,
            Option<i64>,
        );

        let rows: Vec<RowTuple> = sqlx::query_as(
            "SELECT account_key, vendor, label, account_email, credential_json, \
                    expires_at, enabled, priority, status, last_error, last_refreshed_at, last_used_at \
             FROM llm_gateway_accounts \
             ORDER BY priority ASC, id ASC",
        )
        .fetch_all(pool)
        .await
        .map_err(|_| GatewayError::DatabaseUnavailable)?;

        let mut next_snapshot = GatewayRecords::default();
        for (
            account_key,
            vendor_str,
            label,
            account_email,
            credential_json,
            expires_at,
            enabled_int,
            priority,
            status_str,
            last_error,
            last_refreshed_at,
            last_used_at,
        ) in rows
        {
            let Some(vendor) = GatewayVendor::parse(&vendor_str) else {
                continue;
            };
            let bundle = OAuthTokenBundle::open(
                self.secret_resolver.as_ref(),
                &account_key,
                &credential_json,
            )
            .ok();
            let extra_headers = match (&bundle, self.drivers.get(&vendor)) {
                (Some(b), Some(drv)) => drv.extra_headers_for(b),
                _ => Vec::new(),
            };
            let mut status = GatewayAccountStatus::parse(&status_str);
            if bundle.is_none() && status == GatewayAccountStatus::Active {
                status = GatewayAccountStatus::ReauthRequired;
            }
            next_snapshot.accounts.insert(
                account_key.clone(),
                LoadedGatewayAccount {
                    account_key,
                    vendor,
                    label,
                    account_email,
                    credential_json,
                    bundle,
                    extra_headers,
                    expires_at,
                    enabled: enabled_int != 0,
                    priority,
                    status,
                    last_error,
                    last_refreshed_at,
                    last_used_at,
                },
            );
        }
        next_snapshot.rebuild_vendor_index();

        self.leases.replace_records(next_snapshot);
        Ok(())
    }
}

static GLOBAL_GATEWAY_HUB: OnceLock<RwLock<Arc<LlmGatewayHub>>> = OnceLock::new();

/// Process-wide access point matching `SharedMusePool` so `COMPILED_PROVIDER_REGISTRY`
/// (`LlmFactory::build(&self, config: &LlmInstanceConfig)`) can construct `LlmGatewayProvider`
/// without altering static factory signatures.
pub struct SharedGatewayHub;

impl SharedGatewayHub {
    fn cell() -> &'static RwLock<Arc<LlmGatewayHub>> {
        GLOBAL_GATEWAY_HUB.get_or_init(|| {
            RwLock::new(Arc::new(LlmGatewayHub::new(
                None,
                Arc::new(EnvSecretResolver),
            )))
        })
    }

    pub fn global() -> Arc<LlmGatewayHub> {
        Self::cell()
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn global_leases() -> Arc<super::leases::GatewayLeases> {
        Self::global().leases()
    }

    pub fn set_global(hub: Arc<LlmGatewayHub>) {
        let mut guard = Self::cell().write().unwrap_or_else(|p| p.into_inner());
        *guard = hub;
    }
}

pub fn global_gateway_leases() -> Arc<super::leases::GatewayLeases> {
    SharedGatewayHub::global_leases()
}

pub(crate) async fn persist_global_muse_runtime_credential(
    account_key: &str,
    cred: crate::providers::llm::gateway::muse::config::MuseAccountCredential,
    discovered_email: Option<String>,
) {
    SharedGatewayHub::global()
        .persist_muse_runtime_credential(account_key, cred, discovered_email)
        .await;
}

mod accounts;
mod call;
mod lease;
mod oauth;
mod pools;
mod quotas;
mod refresh;
mod runtime_credentials;

pub use call::{
    AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayCallOk, NoLease,
};
