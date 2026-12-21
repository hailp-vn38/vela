//! Model Packages: the model files of each local adapter, downloaded only from the Admin web
//! (ADR 0171).
//!
//! The disk is the source of truth: a package is installed when its adapter's asset manager finds
//! every file. A download job lives in memory only, one per package at a time.

mod job;

#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::Serialize;

use crate::{
    assets::DownloadObserver,
    providers::assets::{AssetError, MODELS_ROOT, ProviderAssetManager},
};

pub(crate) use job::Progress;
use job::{Job, JobAcquirer, Outcome};

/// Moves one remote file to a local path. Production uses HTTP; tests inject bytes.
pub(crate) trait Transfer: Send + Sync {
    fn fetch(
        &self,
        url: &str,
        destination: &Path,
        observer: &dyn DownloadObserver,
    ) -> Result<(), AssetError>;
}

struct HttpTransfer;

impl Transfer for HttpTransfer {
    fn fetch(
        &self,
        url: &str,
        destination: &Path,
        observer: &dyn DownloadObserver,
    ) -> Result<(), AssetError> {
        crate::assets::download(url, destination, observer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PackageState {
    NotInstalled,
    Downloading,
    Installed,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct PackageStatus {
    pub adapter: &'static str,
    #[serde(rename = "type")]
    pub provider_type: &'static str,
    pub display_name: &'static str,
    pub revision: &'static str,
    pub state: PackageState,
    /// Size on disk; present only when installed.
    pub disk_bytes: Option<u64>,
    /// Present only while downloading.
    pub progress: Option<Progress>,
    /// Bounded failure code; present only when the last download failed.
    pub error: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PackageError {
    /// The adapter declares no local model files.
    NotFound,
    /// A download of this package is running.
    Busy,
    /// The package directory could not be removed.
    Disk,
}

struct Package {
    adapter: &'static str,
    provider_type: &'static str,
    display_name: &'static str,
    assets: &'static dyn ProviderAssetManager,
}

type Jobs = Arc<Mutex<HashMap<&'static str, Arc<Job>>>>;

/// Where Model Packages are read from. Production always uses [`ModelInventory::Directory`] at
/// `models/`; the other choices exist for tests through `Startup::with_model_inventory`.
pub enum ModelInventory {
    Directory(PathBuf),
    /// Every package counts as downloaded and nothing is ever downloaded.
    AllInstalled,
}

pub(crate) struct ModelPackages {
    root: PathBuf,
    transfer: Arc<dyn Transfer>,
    jobs: Jobs,
    all_installed: bool,
}

impl Default for ModelPackages {
    fn default() -> Self {
        Self::with_transfer(PathBuf::from(MODELS_ROOT), Arc::new(HttpTransfer))
    }
}

impl ModelPackages {
    pub(crate) fn with_transfer(root: PathBuf, transfer: Arc<dyn Transfer>) -> Self {
        Self {
            root,
            transfer,
            jobs: Arc::new(Mutex::new(HashMap::new())),
            all_installed: false,
        }
    }

    pub(crate) fn from_inventory(inventory: ModelInventory) -> Self {
        match inventory {
            ModelInventory::Directory(root) => Self::with_transfer(root, Arc::new(HttpTransfer)),
            ModelInventory::AllInstalled => Self {
                all_installed: true,
                ..Self::default()
            },
        }
    }

    pub(crate) fn list(&self) -> Vec<PackageStatus> {
        packages()
            .iter()
            .map(|package| self.describe(package))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn status(&self, adapter: &str) -> Option<PackageStatus> {
        find(adapter).map(|package| self.describe(&package))
    }

    /// `None` when the adapter declares no local model files.
    pub(crate) fn installed(&self, adapter: &str) -> Option<bool> {
        find(adapter).map(|package| self.package_installed(&package))
    }

    fn package_installed(&self, package: &Package) -> bool {
        self.all_installed || package.assets.installed(&self.directory(package))
    }

    /// Starts downloading every missing file of the package. Idempotent: a running job is
    /// reported as it is, and an installed package is reported as installed.
    pub(crate) fn start(&self, adapter: &str) -> Result<PackageStatus, PackageError> {
        let package = find(adapter).ok_or(PackageError::NotFound)?;
        {
            let mut jobs = lock(&self.jobs);
            let running = jobs.get(package.adapter).is_some_and(|job| job.running());
            if !running && !self.package_installed(&package) {
                let job = Arc::new(Job::default());
                jobs.insert(package.adapter, Arc::clone(&job));
                self.spawn(&package, job);
            }
        }
        Ok(self.describe(&package))
    }

    pub(crate) fn cancel(&self, adapter: &str) -> Result<PackageStatus, PackageError> {
        let package = find(adapter).ok_or(PackageError::NotFound)?;
        if let Some(job) = lock(&self.jobs).get(package.adapter) {
            job.cancel();
        }
        Ok(self.describe(&package))
    }

    /// Deletes the package directory. Callers check first that no provider uses the adapter.
    pub(crate) fn remove(&self, adapter: &str) -> Result<PackageStatus, PackageError> {
        let package = find(adapter).ok_or(PackageError::NotFound)?;
        {
            // Held through the delete, so a download cannot start into a directory being removed.
            let mut jobs = lock(&self.jobs);
            if jobs.get(package.adapter).is_some_and(|job| job.running()) {
                return Err(PackageError::Busy);
            }
            jobs.remove(package.adapter);
            match std::fs::remove_dir_all(self.directory(&package)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(PackageError::Disk),
            }
        }
        Ok(self.describe(&package))
    }

    fn spawn(&self, package: &Package, job: Arc<Job>) {
        let transfer = Arc::clone(&self.transfer);
        let jobs = Arc::clone(&self.jobs);
        let directory = self.directory(package);
        let adapter = package.adapter;
        let assets = package.assets;
        std::thread::spawn(move || {
            tracing::info!(event = "model_package_download_started", adapter);
            let acquirer = JobAcquirer::new(transfer.as_ref(), &job);
            let outcome = match assets.ensure_into(&acquirer, &directory) {
                Ok(()) => Outcome::Done,
                Err(AssetError::Cancelled) => Outcome::Cancelled,
                Err(error) => {
                    tracing::warn!(event = "model_package_download_failed", adapter, reason = %error);
                    Outcome::Failed(failure_code(&error))
                }
            };
            tracing::info!(
                event = "model_package_download_finished",
                adapter,
                outcome = outcome.as_str()
            );
            let keep = matches!(outcome, Outcome::Failed(_));
            job.finish(outcome);
            let mut jobs = lock(&jobs);
            if !keep
                && jobs
                    .get(adapter)
                    .is_some_and(|current| Arc::ptr_eq(current, &job))
            {
                jobs.remove(adapter);
            }
        });
    }

    fn describe(&self, package: &Package) -> PackageStatus {
        let job = lock(&self.jobs).get(package.adapter).cloned();
        let directory = self.directory(package);
        let (state, progress, error) = match job.as_ref().map(|job| (job.running(), job.failure()))
        {
            Some((true, _)) => (
                PackageState::Downloading,
                job.as_ref().map(|job| job.progress()),
                None,
            ),
            Some((false, Some(code))) => (PackageState::Failed, None, Some(code)),
            _ if self.package_installed(package) => (PackageState::Installed, None, None),
            _ => (PackageState::NotInstalled, None, None),
        };
        PackageStatus {
            adapter: package.adapter,
            provider_type: package.provider_type,
            display_name: package.display_name,
            revision: package.assets.revision(),
            disk_bytes: (state == PackageState::Installed).then(|| disk_bytes(&directory)),
            state,
            progress,
            error,
        }
    }

    fn directory(&self, package: &Package) -> PathBuf {
        self.root.join(package.assets.directory())
    }
}

fn packages() -> Vec<Package> {
    crate::providers::local_model_packages()
        .into_iter()
        .map(|(descriptor, assets)| Package {
            adapter: descriptor.adapter,
            provider_type: descriptor.provider_type.as_str(),
            display_name: descriptor.display_name,
            assets,
        })
        .collect()
}

fn find(adapter: &str) -> Option<Package> {
    packages()
        .into_iter()
        .find(|package| package.adapter == adapter)
}

fn failure_code(error: &AssetError) -> &'static str {
    match error {
        AssetError::Io(_) => "disk_failed",
        AssetError::Transform(_) => "transform_failed",
        _ => "download_failed",
    }
}

fn disk_bytes(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => disk_bytes(&entry.path()),
            Ok(_) => entry.metadata().map_or(0, |metadata| metadata.len()),
            Err(_) => 0,
        })
        .sum()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
