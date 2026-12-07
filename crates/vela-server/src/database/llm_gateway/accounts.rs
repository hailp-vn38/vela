//! Rows of `llm_gateway_accounts`.
use sqlx::SqlitePool;

/// account_key, vendor, label, account_email, credential_json, expires_at, enabled, priority,
/// status, last_error, last_refreshed_at, last_used_at.
pub(crate) type AccountRow = (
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

pub(crate) async fn list(pool: &SqlitePool) -> sqlx::Result<Vec<AccountRow>> {
    sqlx::query_as(
        "SELECT account_key, vendor, label, account_email, credential_json, \
                expires_at, enabled, priority, status, last_error, last_refreshed_at, last_used_at \
         FROM llm_gateway_accounts \
         ORDER BY priority ASC, id ASC",
    )
    .fetch_all(pool)
    .await
}

pub(crate) struct NewAccount<'a> {
    pub account_key: &'a str,
    pub vendor: &'a str,
    pub label: &'a str,
    pub account_email: &'a Option<String>,
    pub credential_json: &'a str,
    pub expires_at: Option<i64>,
    pub now: i64,
}

pub(crate) async fn insert(pool: &SqlitePool, account: NewAccount<'_>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO llm_gateway_accounts (
            account_key, vendor, label, account_email, credential_json,
            expires_at, enabled, priority, status, last_refreshed_at, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, 1, 100, 'active', ?, ?, ?)",
    )
    .bind(account.account_key)
    .bind(account.vendor)
    .bind(account.label)
    .bind(account.account_email)
    .bind(account.credential_json)
    .bind(account.expires_at)
    .bind(account.now)
    .bind(account.now)
    .bind(account.now)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) struct AccountSettings<'a> {
    pub label: &'a str,
    pub enabled: bool,
    pub priority: i64,
    pub status: &'a str,
    /// Set when the account was just re-enabled: its last error no longer applies.
    pub clear_last_error: bool,
    pub now: i64,
}

pub(crate) async fn update_settings(
    pool: &SqlitePool,
    account_key: &str,
    settings: AccountSettings<'_>,
) -> sqlx::Result<()> {
    let sql = if settings.clear_last_error {
        "UPDATE llm_gateway_accounts \
         SET label = ?, enabled = ?, priority = ?, status = ?, last_error = NULL, updated_at = ? \
         WHERE account_key = ?"
    } else {
        "UPDATE llm_gateway_accounts \
         SET label = ?, enabled = ?, priority = ?, status = ?, updated_at = ? \
         WHERE account_key = ?"
    };
    sqlx::query(sql)
        .bind(settings.label)
        .bind(i64::from(settings.enabled))
        .bind(settings.priority)
        .bind(settings.status)
        .bind(settings.now)
        .bind(account_key)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn delete(pool: &SqlitePool, account_key: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM llm_gateway_accounts WHERE account_key = ?")
        .bind(account_key)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn set_credential(
    pool: &SqlitePool,
    account_key: &str,
    credential_json: &str,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE llm_gateway_accounts SET credential_json = ? WHERE account_key = ?")
        .bind(credential_json)
        .bind(account_key)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) struct RefreshedCredential<'a> {
    pub credential_json: &'a str,
    pub account_email: &'a Option<String>,
    pub expires_at: Option<i64>,
    pub now: i64,
}

pub(crate) async fn store_refreshed_credential(
    pool: &SqlitePool,
    account_key: &str,
    refreshed: RefreshedCredential<'_>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE llm_gateway_accounts \
         SET credential_json = ?, account_email = COALESCE(?, account_email), \
             expires_at = ?, status = CASE WHEN enabled = 0 THEN 'disabled' ELSE 'active' END, \
             last_error = NULL, last_refreshed_at = ?, updated_at = ? \
         WHERE account_key = ?",
    )
    .bind(refreshed.credential_json)
    .bind(refreshed.account_email)
    .bind(refreshed.expires_at)
    .bind(refreshed.now)
    .bind(refreshed.now)
    .bind(account_key)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn mark_reauth_required(
    pool: &SqlitePool,
    account_key: &str,
    error_code: &str,
    now: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE llm_gateway_accounts SET status = 'reauth_required', last_error = ?, updated_at = ? WHERE account_key = ?",
    )
    .bind(error_code)
    .bind(now)
    .bind(account_key)
    .execute(pool)
    .await?;
    Ok(())
}
