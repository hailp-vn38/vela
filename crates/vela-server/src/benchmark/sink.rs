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
            schema_version: super::report::REPORT_SCHEMA_VERSION,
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
#[path = "sink_tests.rs"]
mod tests;
