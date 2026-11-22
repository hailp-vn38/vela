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
