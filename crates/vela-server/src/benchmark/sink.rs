use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::Serialize;

use super::BenchmarkErrorCategory;

pub struct ReportSink {
    output: Option<PathBuf>,
    overwrite: bool,
}

impl ReportSink {
    pub fn new(output: Option<PathBuf>, overwrite: bool) -> Self {
        Self { output, overwrite }
    }

    pub fn publish(&self, report: &impl Serialize) -> Result<(), BenchmarkErrorCategory> {
        let Some(output) = self.output.as_deref() else {
            return Ok(());
        };
        write_json_value(output, self.overwrite, report)
    }

    pub fn publish_failure(&self, target: impl Into<String>, category: BenchmarkErrorCategory) {
        if category == BenchmarkErrorCategory::OutputIo {
            return;
        }
        let _ = self.publish(&super::report::FailureReport {
            schema_version: 2,
            status: "failed",
            target: target.into(),
            error_category: category,
        });
    }
}

fn write_json_value(
    path: &Path,
    overwrite: bool,
    value: &impl Serialize,
) -> Result<(), BenchmarkErrorCategory> {
    let parent = path.parent().ok_or(BenchmarkErrorCategory::OutputIo)?;
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|_| BenchmarkErrorCategory::OutputIo)?;
    }
    let name = path.file_name().ok_or(BenchmarkErrorCategory::OutputIo)?;
    let temporary = parent.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let payload = serde_json::to_vec_pretty(value).map_err(|_| BenchmarkErrorCategory::OutputIo)?;
    let mut created = false;
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|_| BenchmarkErrorCategory::OutputIo)?;
        created = true;
        file.write_all(&payload)
            .and_then(|_| file.sync_all())
            .map_err(|_| BenchmarkErrorCategory::OutputIo)?;
        if overwrite {
            fs::rename(&temporary, path).map_err(|_| BenchmarkErrorCategory::OutputIo)?;
        } else {
            fs::hard_link(&temporary, path).map_err(|_| BenchmarkErrorCategory::OutputIo)?;
        }
        Ok(())
    })();
    if created {
        let cleanup = fs::remove_file(&temporary);
        let cleanup_failed =
            cleanup.is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound);
        if result.is_ok() && cleanup_failed {
            return Err(BenchmarkErrorCategory::OutputIo);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::ReportSink;
    use crate::benchmark::BenchmarkErrorCategory;

    static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

    fn temporary_directory() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "provider-bench-output-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed),
        ))
    }

    fn temporary_file(path: &std::path::Path) -> std::path::PathBuf {
        path.parent().unwrap().join(format!(
            ".{}.{}.tmp",
            path.file_name().unwrap().to_string_lossy(),
            std::process::id()
        ))
    }

    #[test]
    fn output_without_a_destination_is_a_noop() {
        ReportSink::new(None, false)
            .publish(&serde_json::json!({"status": "passed"}))
            .unwrap();
    }

    #[test]
    fn output_without_overwrite_never_replaces_an_existing_file() {
        let directory = temporary_directory();
        fs::create_dir(&directory).unwrap();
        let path = directory.join("report.json");
        fs::write(&path, "original").unwrap();

        assert_eq!(
            ReportSink::new(Some(path.clone()), false)
                .publish(&serde_json::json!({"status": "passed"})),
            Err(BenchmarkErrorCategory::OutputIo)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert!(!temporary_file(&path).exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn output_publish_and_overwrite_are_explicit() {
        let directory = temporary_directory();
        fs::create_dir(&directory).unwrap();
        let path = directory.join("report.json");

        let sink = ReportSink::new(Some(path.clone()), false);
        sink.publish(&serde_json::json!({"version": 1})).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\n  \"version\": 1\n}");
        assert!(!temporary_file(&path).exists());

        ReportSink::new(Some(path.clone()), true)
            .publish(&serde_json::json!({"version": 2}))
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\n  \"version\": 2\n}");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn output_creates_a_missing_parent_directory() {
        let directory = temporary_directory();
        let path = directory.join("nested").join("report.json");

        ReportSink::new(Some(path.clone()), false)
            .publish(&serde_json::json!({"version": 1}))
            .unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), "{\n  \"version\": 1\n}");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failure_output_contains_only_the_stable_category() {
        let directory = temporary_directory();
        fs::create_dir(&directory).unwrap();
        let path = directory.join("report.json");

        ReportSink::new(Some(path.clone()), false)
            .publish_failure("tts_provider", BenchmarkErrorCategory::ModelPreparation);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "{\n  \"schema_version\": 2,\n  \"status\": \"failed\",\n  \"target\": \"tts_provider\",\n  \"error_category\": \"model_preparation\"\n}"
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn publish_failure_does_not_write_an_output_io_failure() {
        let directory = temporary_directory();
        fs::create_dir(&directory).unwrap();
        let path = directory.join("report.json");

        ReportSink::new(Some(path.clone()), false)
            .publish_failure("tts_provider", BenchmarkErrorCategory::OutputIo);

        assert!(!path.exists());
        fs::remove_dir_all(directory).unwrap();
    }
}
