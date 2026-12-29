//! The firmware each Device reported and the release chosen for it.
use super::{
    Database, DatabaseError,
    audit::{AuditOutcome, audit},
    map_sqlx_error,
};
use crate::services::firmware::{FirmwareReport, Step};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize, sqlx::FromRow)]
pub(crate) struct DeviceFirmware {
    pub device_id: String,
    pub name: Option<String>,
    pub version: Option<String>,
    pub build_id: Option<String>,
    pub board_type: Option<String>,
    pub board_name: Option<String>,
    pub updatable: i64,
    #[serde(skip)]
    pub slot_size: Option<i64>,
    pub poll_seconds: Option<i64>,
    pub reported_at: Option<i64>,
    pub release_id: Option<String>,
    #[serde(skip)]
    pub ticket: Option<String>,
    pub state: Option<String>,
    pub attempts: i64,
    /// Downloads of this release that never reached the last byte.
    #[serde(skip)]
    pub interrupted: i64,
    pub error: Option<String>,
    pub updated_at: Option<i64>,
}

const SELECT: &str = "SELECT d.device_id, d.name, f.version, f.build_id, f.board_type, \
     f.board_name, COALESCE(f.updatable, 0) AS updatable, f.slot_size, f.poll_seconds, \
     f.reported_at, f.release_id, f.ticket, f.state, COALESCE(f.attempts, 0) AS attempts, \
     COALESCE(f.interrupted, 0) AS interrupted, f.error, f.updated_at \
     FROM devices d LEFT JOIN device_firmware f ON f.device_row_id = d.id ";

impl Database {
    /// Physical Devices only; a Device that never reported has empty firmware fields.
    pub(crate) async fn list_device_firmware(&self) -> Result<Vec<DeviceFirmware>, DatabaseError> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SELECT} WHERE d.kind = 'physical' ORDER BY d.device_id"
        )))
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }

    pub(crate) async fn device_firmware(
        &self,
        device_id: &str,
    ) -> Result<Option<DeviceFirmware>, DatabaseError> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SELECT} WHERE d.kind = 'physical' AND d.device_id = ?"
        )))
        .bind(device_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }

    /// The update a download ticket belongs to, while its Device is enabled.
    pub(crate) async fn device_firmware_by_ticket(
        &self,
        ticket: &str,
    ) -> Result<Option<DeviceFirmware>, DatabaseError> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SELECT} WHERE d.enabled = 1 AND f.ticket = ?"
        )))
        .bind(ticket)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)
    }

    pub(crate) async fn report_device_firmware(
        &self,
        device_row_id: i64,
        report: &FirmwareReport,
        now: i64,
    ) -> Result<DeviceFirmware, DatabaseError> {
        sqlx::query(
            "INSERT INTO device_firmware (device_row_id, version, build_id, board_type, \
                 board_name, updatable, slot_size, poll_seconds, reported_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(device_row_id) DO UPDATE SET version = excluded.version, \
                 build_id = excluded.build_id, board_type = excluded.board_type, \
                 board_name = excluded.board_name, updatable = excluded.updatable, \
                 slot_size = excluded.slot_size, poll_seconds = excluded.poll_seconds, \
                 reported_at = excluded.reported_at",
        )
        .bind(device_row_id)
        .bind(&report.version)
        .bind(&report.build_id)
        .bind(&report.board_type)
        .bind(&report.board_name)
        .bind(i64::from(report.updatable))
        .bind(report.slot_size)
        .bind(report.poll_seconds)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE d.id = ?")))
            .bind(device_row_id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_sqlx_error)
    }

    /// Moves an update from the step in `from`. `false` when it is no longer there.
    /// A finished update gives up its ticket, which ends its download URLs.
    pub(crate) async fn move_device_firmware(
        &self,
        ticket: &str,
        from: &DeviceFirmware,
        to: &Step<'_>,
        now: i64,
    ) -> Result<bool, DatabaseError> {
        let finished = matches!(to.state, "done" | "failed");
        sqlx::query(
            "UPDATE device_firmware SET state = ?, attempts = ?, interrupted = ?, error = ?, \
                 updated_at = ?, ticket = CASE WHEN ? THEN NULL ELSE ticket END \
             WHERE ticket = ? AND state = ? AND attempts = ?",
        )
        .bind(to.state)
        .bind(to.attempts)
        .bind(to.interrupted)
        .bind(to.error)
        .bind(now)
        .bind(finished)
        .bind(ticket)
        .bind(&from.state)
        .bind(from.attempts)
        .execute(&self.pool)
        .await
        .map(|result| result.rows_affected() == 1)
        .map_err(map_sqlx_error)
    }

    pub(crate) async fn set_device_firmware_state(
        &self,
        ticket: &str,
        state: &str,
        now: i64,
    ) -> Result<(), DatabaseError> {
        sqlx::query("UPDATE device_firmware SET state = ?, updated_at = ? WHERE ticket = ?")
            .bind(state)
            .bind(now)
            .bind(ticket)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(map_sqlx_error)
    }

    /// Chooses `release_id` for the Device and starts over with a new ticket.
    pub(crate) async fn choose_device_firmware(
        &self,
        device_id: &str,
        release_id: &str,
        ticket: &str,
        now: i64,
        request: &str,
    ) -> Result<(), DatabaseError> {
        self.change_device_firmware(device_id, "firmware_update", request, |id| {
            sqlx::query(
                "UPDATE device_firmware SET release_id = ?, ticket = ?, state = 'waiting', \
                     attempts = 0, interrupted = 0, error = NULL, updated_at = ? WHERE device_row_id = ?",
            )
            .bind(release_id)
            .bind(ticket)
            .bind(now)
            .bind(id)
        })
        .await
    }

    pub(crate) async fn clear_device_firmware(
        &self,
        device_id: &str,
        now: i64,
        request: &str,
    ) -> Result<(), DatabaseError> {
        self.change_device_firmware(device_id, "firmware_cancel", request, |id| {
            sqlx::query(
                "UPDATE device_firmware SET release_id = NULL, ticket = NULL, state = NULL, \
                     attempts = 0, interrupted = 0, error = NULL, updated_at = ? WHERE device_row_id = ?",
            )
            .bind(now)
            .bind(id)
        })
        .await
    }

    async fn change_device_firmware<'q>(
        &self,
        device_id: &str,
        action: &str,
        request: &str,
        update: impl FnOnce(i64) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    ) -> Result<(), DatabaseError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;
        let id: i64 = sqlx::query_scalar("SELECT id FROM devices WHERE device_id = ?")
            .bind(device_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;
        let changed = update(id)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx_error)?
            .rows_affected();
        audit(
            &mut *tx,
            request,
            "device",
            Some(id),
            action,
            None,
            None,
            AuditOutcome::Success,
            changed,
        )
        .await
        .map_err(map_sqlx_error)?;
        tx.commit().await.map_err(map_sqlx_error)
    }

    pub(crate) async fn audit_firmware_release(
        &self,
        request: &str,
        action: &str,
    ) -> Result<(), DatabaseError> {
        audit(
            &self.pool,
            request,
            "firmware_release",
            None,
            action,
            None,
            None,
            AuditOutcome::Success,
            1,
        )
        .await
        .map_err(map_sqlx_error)
    }
}
