//! The steps of one Device's update.
//!
//! `waiting` → `downloading` → `installing` → `done`. A Device that got every file and still
//! reports its old build failed to install it or rolled back; it is offered the release again
//! until [`MAX_ATTEMPTS`], then the update is `failed`. Without that end a broken release would
//! be installed and rolled back forever.
use super::{FirmwareReport, FirmwareStore, Release};
use crate::database::{Database, DatabaseError, device_firmware::DeviceFirmware};

const MAX_ATTEMPTS: i64 = 3;
/// A Device asks again only after its download ended, so a report in `downloading` means it was cut
/// short. A poor network deserves more tries than a bad build, but a Device that refuses the image
/// must not fetch it forever.
const MAX_INTERRUPTED: i64 = 10;

/// A release to hand to a Device, with the ticket its download URLs carry.
pub(crate) struct Offer {
    pub release: Release,
    pub ticket: String,
}

/// Stores what the Device reported, moves its update along, and returns the release it should
/// install, if any.
pub(crate) async fn offer_for(
    database: &Database,
    store: &FirmwareStore,
    device_row_id: i64,
    report: &FirmwareReport,
    now: i64,
) -> Result<Option<Offer>, DatabaseError> {
    let row = database
        .report_device_firmware(device_row_id, report, now)
        .await?;
    let (Some(release_id), Some(ticket)) = (row.release_id.as_deref(), row.ticket.as_deref())
    else {
        return Ok(None);
    };
    let release = store.get(release_id);
    let step = match &release {
        Some(release) => next_step(&row, report, release),
        None => Step {
            error: Some("release_missing"),
            ..Step::keep(&row, "failed")
        },
    };
    if step != Step::keep(&row, row.state.as_deref().unwrap_or_default())
        && !database
            .move_device_firmware(ticket, &row, &step, now)
            .await?
    {
        // The Admin or a finished download got there first; the next report sees the result.
        return Ok(None);
    }
    Ok(release
        .filter(|_| !matches!(step.state, "done" | "failed"))
        .map(|release| Offer {
            release,
            ticket: ticket.to_owned(),
        }))
}

/// Where an update goes after a report.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Step<'a> {
    pub state: &'a str,
    pub attempts: i64,
    pub interrupted: i64,
    pub error: Option<&'static str>,
}

impl<'a> Step<'a> {
    fn keep(row: &DeviceFirmware, state: &'a str) -> Self {
        Self {
            state,
            attempts: row.attempts,
            interrupted: row.interrupted,
            error: None,
        }
    }
}

fn next_step(row: &DeviceFirmware, report: &FirmwareReport, release: &Release) -> Step<'static> {
    let running = report.build_id.as_deref() == Some(&release.build_id);
    if running {
        return Step::keep(row, if report.trial { "installing" } else { "done" });
    }
    if let Some(error) = unsuitable(row, release) {
        return Step {
            error: Some(error),
            ..Step::keep(row, "failed")
        };
    }
    let busy = report.updating.as_deref() == Some(&release.build_id);
    let mut step = Step::keep(row, "waiting");
    match row.state.as_deref() {
        Some("downloading") if busy => step.state = "downloading",
        Some("downloading") => {
            step.interrupted += 1;
            if step.interrupted >= MAX_INTERRUPTED {
                step.state = "failed";
                step.error = Some("download_failed");
            }
        }
        Some("installing") if busy => step.state = "installing",
        Some("installing") => {
            step.attempts += 1;
            if step.attempts >= MAX_ATTEMPTS {
                step.state = "failed";
                step.error = Some("install_failed");
            }
        }
        _ => {}
    }
    step
}

/// Why this Device cannot run `release`. Two boards can share a chip, so nothing on the Device
/// itself would refuse an image built for the other one.
pub(crate) fn unsuitable(row: &DeviceFirmware, release: &Release) -> Option<&'static str> {
    if row.board_type.as_deref() != Some(&release.board_type)
        || row.board_name.as_deref() != Some(&release.board_name)
    {
        return Some("board_mismatch");
    }
    if row.updatable == 0 {
        return Some("not_updatable");
    }
    let largest = release.over_the_air().map(|a| a.size).max().unwrap_or(0);
    row.slot_size
        .is_some_and(|slot| largest > slot as u64)
        .then_some("image_too_large")
}

/// The Device received its last file.
pub(crate) async fn download_finished(database: &Database, ticket: &str, now: i64) {
    if let Err(error) = database
        .set_device_firmware_state(ticket, "installing", now)
        .await
    {
        tracing::warn!(event = "firmware_download_state_failed", %error, "could not store a finished firmware download");
    }
}
