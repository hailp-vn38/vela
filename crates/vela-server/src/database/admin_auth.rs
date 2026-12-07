//! The single `admin_auth` row: the Admin Password hash and Password Login switch.
use sqlx::{SqliteConnection, SqlitePool};

#[derive(sqlx::FromRow)]
pub(crate) struct AdminAuthRow {
    pub(crate) password_login_enabled: i64,
    pub(crate) password_hash: String,
    pub(crate) must_change_password: i64,
    pub(crate) revision: i64,
}

pub(crate) async fn read(pool: &SqlitePool) -> sqlx::Result<AdminAuthRow> {
    sqlx::query_as::<_, AdminAuthRow>(
        "SELECT password_login_enabled, password_hash, must_change_password, revision
         FROM admin_auth WHERE id = 1",
    )
    .fetch_one(pool)
    .await
}

/// Stores the default hash only while no password hash exists yet.
pub(crate) async fn seed_default(pool: &SqlitePool, hash: String, now: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE admin_auth
         SET password_login_enabled = 1, password_hash = ?, must_change_password = 1,
             updated_at = ?
         WHERE id = 1 AND password_hash = ''",
    )
    .bind(hash)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// Puts the default hash back with a forced change; returns the prior and new revision.
pub(crate) async fn reset_to_default(
    conn: &mut SqliteConnection,
    hash: String,
    now: i64,
) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as(
        "UPDATE admin_auth
         SET password_login_enabled = 1, password_hash = ?, must_change_password = 1,
             revision = revision + 1, updated_at = ?
         WHERE id = 1
         RETURNING revision - 1, revision",
    )
    .bind(hash)
    .bind(now)
    .fetch_one(conn)
    .await
}

/// Each write below applies only at `revision`; `false` means another write won.
pub(crate) async fn set_password(
    conn: &mut SqliteConnection,
    hash: String,
    revision: i64,
    new_revision: i64,
    now: i64,
) -> sqlx::Result<bool> {
    let updated = sqlx::query(
        "UPDATE admin_auth
         SET password_hash = ?, must_change_password = 0, revision = ?, updated_at = ?
         WHERE id = 1 AND revision = ?",
    )
    .bind(hash)
    .bind(new_revision)
    .bind(now)
    .bind(revision)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn bump_revision(
    conn: &mut SqliteConnection,
    revision: i64,
    new_revision: i64,
    now: i64,
) -> sqlx::Result<bool> {
    let updated = sqlx::query(
        "UPDATE admin_auth SET revision = ?, updated_at = ? WHERE id = 1 AND revision = ?",
    )
    .bind(new_revision)
    .bind(now)
    .bind(revision)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}

pub(crate) async fn set_password_login(
    conn: &mut SqliteConnection,
    enabled: bool,
    revision: i64,
    now: i64,
) -> sqlx::Result<bool> {
    let updated = sqlx::query(
        "UPDATE admin_auth SET password_login_enabled = ?, updated_at = ?
         WHERE id = 1 AND revision = ?",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(revision)
    .execute(conn)
    .await?;
    Ok(updated.rows_affected() == 1)
}
