use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::*;

const SILERO: &str = "silero_onnx";

/// Writes a few bytes per file, or fails, or waits for a cancel, as the test asks.
#[derive(Default)]
struct FakeTransfer {
    fail: AtomicBool,
    hold: AtomicBool,
}

impl Transfer for FakeTransfer {
    fn fetch(
        &self,
        _url: &str,
        destination: &Path,
        observer: &dyn DownloadObserver,
    ) -> Result<(), AssetError> {
        if self.fail.load(Ordering::Relaxed) {
            return Err(AssetError::Download("offline".into()));
        }
        while self.hold.load(Ordering::Relaxed) {
            observer.progress(3, Some(10));
            if observer.cancelled() {
                return Err(AssetError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::write(destination, b"model")?;
        observer.progress(5, Some(5));
        Ok(())
    }
}

fn packages(transfer: Arc<FakeTransfer>) -> (tempfile::TempDir, ModelPackages) {
    let root = tempfile::tempdir().unwrap();
    let packages = ModelPackages::with_transfer(root.path().to_path_buf(), transfer);
    (root, packages)
}

fn wait_until(packages: &ModelPackages, accept: impl Fn(&PackageStatus) -> bool) -> PackageStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = packages.status(SILERO).unwrap();
        if accept(&status) {
            return status;
        }
        assert!(Instant::now() < deadline, "timed out at {status:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn every_local_adapter_is_listed_and_remote_ones_are_not() {
    let (_root, packages) = packages(Arc::default());
    let listed: Vec<_> = packages
        .list()
        .iter()
        .map(|status| status.adapter)
        .collect();
    assert!(listed.contains(&SILERO));
    assert!(listed.contains(&"campplus_sherpa"));
    assert!(!listed.contains(&"openai"));
    assert_eq!(packages.installed("openai"), None);
    assert_eq!(
        packages.start("openai").unwrap_err(),
        PackageError::NotFound
    );
}

#[test]
fn a_download_installs_the_package_and_reports_its_size() {
    let (_root, packages) = packages(Arc::default());
    assert_eq!(packages.installed(SILERO), Some(false));
    assert_eq!(
        packages.status(SILERO).unwrap().state,
        PackageState::NotInstalled
    );

    packages.start(SILERO).unwrap();
    let status = wait_until(&packages, |status| status.state == PackageState::Installed);

    assert_eq!(packages.installed(SILERO), Some(true));
    assert!(status.disk_bytes.unwrap() > 0);
    assert!(status.progress.is_none());
}

#[test]
fn a_running_download_reports_progress_and_cancel_leaves_nothing_behind() {
    let transfer = Arc::new(FakeTransfer::default());
    transfer.hold.store(true, Ordering::Relaxed);
    let (root, packages) = packages(Arc::clone(&transfer));

    packages.start(SILERO).unwrap();
    let running = wait_until(&packages, |status| {
        status
            .progress
            .as_ref()
            .is_some_and(|progress| progress.current_file_bytes == 3)
    });
    let progress = running.progress.unwrap();
    assert_eq!(running.state, PackageState::Downloading);
    assert_eq!(progress.current_file, "silero_vad.onnx");
    assert_eq!(progress.current_file_expected_bytes, Some(10));
    assert_eq!(packages.remove(SILERO).unwrap_err(), PackageError::Busy);

    packages.cancel(SILERO).unwrap();
    let status = wait_until(&packages, |status| {
        status.state != PackageState::Downloading
    });

    assert_eq!(status.state, PackageState::NotInstalled);
    assert_eq!(status.error, None);
    let leftovers: Vec<_> = walk(root.path());
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_failed_download_is_reported_until_the_next_attempt() {
    let transfer = Arc::new(FakeTransfer::default());
    transfer.fail.store(true, Ordering::Relaxed);
    let (_root, packages) = packages(Arc::clone(&transfer));

    packages.start(SILERO).unwrap();
    let failed = wait_until(&packages, |status| status.state == PackageState::Failed);
    assert_eq!(failed.error, Some("download_failed"));

    transfer.fail.store(false, Ordering::Relaxed);
    packages.start(SILERO).unwrap();
    wait_until(&packages, |status| status.state == PackageState::Installed);
}

#[test]
fn removing_a_package_deletes_its_files() {
    let (_root, packages) = packages(Arc::default());
    packages.start(SILERO).unwrap();
    wait_until(&packages, |status| status.state == PackageState::Installed);

    let status = packages.remove(SILERO).unwrap();

    assert_eq!(status.state, PackageState::NotInstalled);
    assert_eq!(packages.installed(SILERO), Some(false));
}

fn walk(path: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                walk(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}
