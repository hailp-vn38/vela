//! Firmware releases uploaded on the Admin web, and which one each Device should run.
//!
//! Devices pull: `/voice/ota` reports what a Device runs and answers with the release chosen for
//! it. The server compares build ids, never version numbers, so a rebuild of the same version and
//! an older release both install. A release a Device keeps coming back from is given up on.

mod report;
mod store;
mod update;

pub(crate) use report::FirmwareReport;
pub(crate) use store::{ArtifactKind, FirmwareStore, Release, UploadError, valid_name};
pub(crate) use update::{Offer, Step, download_finished, offer_for, unsuitable};

/// One uploaded file. nginx in front of the server allows the same.
pub(crate) const MAX_ARTIFACT_BYTES: usize = 32 * 1024 * 1024;
