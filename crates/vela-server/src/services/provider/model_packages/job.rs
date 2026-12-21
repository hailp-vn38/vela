//! One in-memory download job and the acquirer that reports its progress.

use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
};

use serde::Serialize;

use super::{Transfer, lock};
use crate::{
    assets::DownloadObserver,
    providers::assets::{AssetAcquirer, AssetError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Done,
    Cancelled,
    Failed(&'static str),
}

impl Outcome {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Cancelled => "cancelled",
            Self::Failed(code) => code,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Progress {
    /// Bytes written across every file of this job, the current one included.
    pub downloaded_bytes: u64,
    pub files_done: u32,
    /// File name being downloaded, without its directory.
    pub current_file: String,
    pub current_file_bytes: u64,
    pub current_file_expected_bytes: Option<u64>,
}

#[derive(Default)]
pub(super) struct Job {
    cancelled: AtomicBool,
    finished_bytes: AtomicU64,
    files_done: AtomicU32,
    file_bytes: AtomicU64,
    /// Zero when the server sent no `Content-Length`.
    file_expected: AtomicU64,
    current_file: Mutex<String>,
    outcome: Mutex<Option<Outcome>>,
}

impl Job {
    pub(super) fn running(&self) -> bool {
        lock(&self.outcome).is_none()
    }

    pub(super) fn failure(&self) -> Option<&'static str> {
        match *lock(&self.outcome) {
            Some(Outcome::Failed(code)) => Some(code),
            _ => None,
        }
    }

    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub(super) fn finish(&self, outcome: Outcome) {
        *lock(&self.outcome) = Some(outcome);
    }

    pub(super) fn progress(&self) -> Progress {
        let file_bytes = self.file_bytes.load(Ordering::Relaxed);
        let expected = self.file_expected.load(Ordering::Relaxed);
        Progress {
            downloaded_bytes: self.finished_bytes.load(Ordering::Relaxed) + file_bytes,
            files_done: self.files_done.load(Ordering::Relaxed),
            current_file: lock(&self.current_file).clone(),
            current_file_bytes: file_bytes,
            current_file_expected_bytes: (expected > 0).then_some(expected),
        }
    }

    fn begin_file(&self, destination: &Path) {
        let name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.trim_end_matches(".part").to_owned())
            .unwrap_or_default();
        *lock(&self.current_file) = name;
        self.file_bytes.store(0, Ordering::Relaxed);
        self.file_expected.store(0, Ordering::Relaxed);
    }

    fn end_file(&self) {
        let bytes = self.file_bytes.swap(0, Ordering::Relaxed);
        self.finished_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.files_done.fetch_add(1, Ordering::Relaxed);
    }
}

impl DownloadObserver for Job {
    fn progress(&self, downloaded_bytes: u64, expected_bytes: Option<u64>) {
        self.file_bytes.store(downloaded_bytes, Ordering::Relaxed);
        self.file_expected
            .store(expected_bytes.unwrap_or(0), Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Feeds an asset manager's `ensure_into` through one job, so every file it fetches is counted
/// and a cancel stops the next chunk.
pub(super) struct JobAcquirer<'a> {
    transfer: &'a dyn Transfer,
    job: &'a Job,
}

impl<'a> JobAcquirer<'a> {
    pub(super) fn new(transfer: &'a dyn Transfer, job: &'a Job) -> Self {
        Self { transfer, job }
    }
}

impl AssetAcquirer for JobAcquirer<'_> {
    fn acquire(&self, url: &str, destination: &Path) -> Result<(), AssetError> {
        if self.job.cancelled() {
            return Err(AssetError::Cancelled);
        }
        self.job.begin_file(destination);
        self.transfer.fetch(url, destination, self.job)?;
        self.job.end_file();
        Ok(())
    }
}
