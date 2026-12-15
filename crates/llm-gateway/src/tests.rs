use std::{collections::BTreeMap, sync::Arc};

use secrets::credentials::CredentialCipher;
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use url::Url;

use super::{
    AttemptFailure, FailureKind, FakeOAuthVendorDriver, GatewayAccountStatus, GatewayBinding,
    GatewayCallErrorKind, GatewayCallOutcome, GatewayError, GatewayVendor,
    ImportCookieAccountRequest, LlmGatewayHub, NoLease, OAuthCallbackSubmission, OAuthLoginMode,
    OAuthPollStatus, OAuthVendorDriver, StartOAuthLoginRequest, UpdateGatewayAccountPatch,
};

/// The tables the gateway reads, as the vela-server migrations leave them: `providers` (0001,
/// only the columns the gateway queries), `llm_gateway_accounts` (0138, 0139, 0140) and
/// `llm_gateway_models` (0152).
const TEST_SCHEMA: &str = "
CREATE TABLE providers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    type TEXT NOT NULL,
    config_json TEXT NOT NULL
);

CREATE TABLE llm_gateway_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_key TEXT NOT NULL UNIQUE CHECK (length(account_key) BETWEEN 3 AND 128),
    vendor TEXT NOT NULL CHECK (
        vendor IN ('anthropic', 'openai_codex', 'gemini', 'github_copilot', 'muse')
    ),
    label TEXT NOT NULL CHECK (length(label) BETWEEN 1 AND 256),
    account_email TEXT CHECK (account_email IS NULL OR length(account_email) <= 320),
    credential_json TEXT NOT NULL CHECK (length(credential_json) <= 65536),
    expires_at INTEGER,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    priority INTEGER NOT NULL DEFAULT 100 CHECK (priority BETWEEN 0 AND 10000),
    status TEXT NOT NULL DEFAULT 'active' CHECK (
        status IN ('active', 'expired', 'reauth_required', 'disabled')
    ),
    last_error TEXT CHECK (last_error IS NULL OR length(last_error) <= 1024),
    last_refreshed_at INTEGER,
    last_used_at INTEGER,
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_llm_gateway_accounts_vendor_enabled
    ON llm_gateway_accounts (vendor, enabled, priority ASC, id ASC);

CREATE TABLE llm_gateway_models (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    model_ref TEXT NOT NULL UNIQUE,
    vendor TEXT NOT NULL CHECK (
        vendor IN ('anthropic', 'openai_codex', 'gemini', 'github_copilot', 'muse')
    ),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 256),
    display_name TEXT NOT NULL CHECK (length(display_name) BETWEEN 1 AND 256),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    tags_json TEXT NOT NULL,
    context_limit_tokens INTEGER CHECK (context_limit_tokens IS NULL OR context_limit_tokens > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    reasoning_effort TEXT,
    temperature_percent INTEGER CHECK (
        temperature_percent IS NULL OR temperature_percent BETWEEN 0 AND 200
    ),
    timeout_profile TEXT,
    first_byte_ms INTEGER CHECK (first_byte_ms IS NULL OR first_byte_ms > 0),
    idle_ms INTEGER CHECK (idle_ms IS NULL OR idle_ms > 0),
    max_total_ms INTEGER CHECK (max_total_ms IS NULL OR max_total_ms > 0),
    options_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
";

/// In-memory SQLite holding the gateway schema. One connection, so every query sees one database.
async fn test_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory sqlite connect");
    sqlx::raw_sql(TEST_SCHEMA)
        .execute(&pool)
        .await
        .expect("gateway test schema");
    pool
}

pub(crate) async fn test_hub_with_fakes() -> (
    Arc<LlmGatewayHub>,
    BTreeMap<GatewayVendor, Arc<FakeOAuthVendorDriver>>,
    SqlitePool,
) {
    let db = test_pool().await;

    let cipher: Arc<dyn secrets::secrets::SecretResolver> =
        Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let mut fake_map = BTreeMap::new();
    let mut dyn_map: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    for vendor in GatewayVendor::ALL {
        let fake = Arc::new(FakeOAuthVendorDriver::new(vendor));
        fake_map.insert(vendor, Arc::clone(&fake));
        dyn_map.insert(vendor, fake);
    }

    let hub = Arc::new(LlmGatewayHub::with_drivers(
        Some(db.clone()),
        cipher,
        dyn_map,
    ));
    (hub, fake_map, db)
}

mod account_health;
mod account_lifecycle;
mod call_options;
mod gateway_call;
mod invariants;
mod model_gate;
mod model_ref;
mod models;
mod muse_runtime;
mod oauth;
mod quotas;
mod refresh_failures;
mod store;
