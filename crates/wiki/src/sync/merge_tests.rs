use super::*;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn doc_path_for_keeps_only_vault_markdown() {
    assert_eq!(
        doc_path_for(Path::new("wiki/a.md")).as_deref(),
        Some("wiki/a.md")
    );
    assert_eq!(
        doc_path_for(Path::new("sources/x/y.md")).as_deref(),
        Some("sources/x/y.md")
    );
    assert_eq!(doc_path_for(Path::new(".gitignore")), None);
    assert_eq!(doc_path_for(Path::new("wiki/image.png")), None);
}

#[test]
fn conflict_copy_name_gets_a_suffix_when_taken() {
    let dir = tempfile::tempdir().unwrap();
    let first = conflict_copy_path(dir.path(), Path::new("wiki/a.md"), "2026-01-02", "host");
    assert_eq!(first, Path::new("wiki/a (conflict 2026-01-02 host).md"));
    fs::create_dir_all(dir.path().join("wiki")).unwrap();
    fs::write(dir.path().join(&first), "x").unwrap();
    let second = conflict_copy_path(dir.path(), Path::new("wiki/a.md"), "2026-01-02", "host");
    assert_eq!(second, Path::new("wiki/a (conflict 2026-01-02 host) 2.md"));
}

#[test]
fn host_names_are_made_filename_safe() {
    assert_eq!(safe_filename_part("my host/01"), "my-host-01");
    assert_eq!(safe_filename_part("..."), "remote");
}

#[test]
fn utc_date_matches_known_timestamps() {
    assert_eq!(utc_date(UNIX_EPOCH), "1970-01-01");
    assert_eq!(
        utc_date(UNIX_EPOCH + Duration::from_secs(1_709_164_800)),
        "2024-02-29"
    );
}

#[test]
fn existing_conflict_copies_are_collected_recursively() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("wiki/deep");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("p (conflict 2026-01-02 h).md"), "x").unwrap();
    fs::write(nested.join("p.md"), "x").unwrap();
    let mut copies = Vec::new();
    collect_conflict_copies(dir.path(), "wiki", &mut copies);
    assert_eq!(copies, ["wiki/deep/p (conflict 2026-01-02 h).md"]);
}
