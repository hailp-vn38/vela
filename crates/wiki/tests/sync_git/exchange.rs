use crate::common::*;
use std::fs;
use std::io::Write;
use wiki::{SyncError, SyncStatus, VaultEvent};

#[test]
fn two_vaults_exchange_markdown_and_publish_external_event() {
    if skip_without_git() {
        return;
    }
    let p = pair(|_| {});
    let mut statuses = p.b.sync().subscribe();
    let mut events = p.b.subscribe();
    write_page(&p.a, "wiki/remote-page.md", "# Remote Page\nneedle\n");
    p.a.sync().run().unwrap();
    let message = String::from_utf8(git(&p.a_root, &["log", "-1", "--format=%B"]).stdout).unwrap();
    assert!(message.contains("Origin: ui"));

    let report = p.b.sync().run().unwrap();
    assert!(matches!(statuses.try_recv(), Ok(SyncStatus::Syncing)));
    assert!(matches!(statuses.try_recv(), Ok(SyncStatus::Idle { .. })));
    assert!(
        report
            .pulled
            .iter()
            .any(|path| path == "wiki/remote-page.md")
    );
    assert_eq!(
        p.b.files().read("wiki/remote-page.md").unwrap().content,
        "# Remote Page\nneedle\n"
    );
    let hits =
        p.b.search()
            .run(&wiki::SearchQuery::new("needle"), wiki::SearchMode::Lex)
            .unwrap();
    assert!(hits.iter().any(|hit| hit.path == "wiki/remote-page.md"));
    let external = loop {
        match events.try_recv() {
            Ok(VaultEvent::External { paths }) => break paths,
            Ok(_) => continue,
            Err(error) => panic!("expected External event, got {error:?}"),
        }
    };
    assert!(external.iter().any(|path| path == "wiki/remote-page.md"));
}

#[test]
fn concurrent_page_edits_preserve_local_and_create_remote_conflict_copy() {
    if skip_without_git() {
        return;
    }
    let p = pair(|a| write_page(a, "wiki/shared.md", "# Shared\nbase\n"));
    write_page(&p.a, "wiki/shared.md", "# Shared\nchange from A\n");
    write_page(&p.b, "wiki/shared.md", "# Shared\nchange from B\n");
    p.a.sync().run().unwrap();

    let report = p.b.sync().run().unwrap();
    assert_eq!(
        p.b.files().read("wiki/shared.md").unwrap().content,
        "# Shared\nchange from B\n"
    );
    assert!(!report.conflicts.is_empty());
    assert!(matches!(p.b.sync().status(), SyncStatus::Conflicted { .. }));

    let copy = fs::read_dir(p.b_root.join("wiki"))
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("shared (conflict ")
        })
        .expect("remote version should be saved as a conflict copy");
    assert_eq!(
        fs::read_to_string(copy.path()).unwrap(),
        "# Shared\nchange from A\n"
    );

    fs::remove_file(copy.path()).unwrap();
    p.b.sync().run().unwrap();
    assert!(matches!(p.b.sync().status(), SyncStatus::Idle { .. }));
    assert_clean(&p.a_root);
    assert_clean(&p.b_root);
}

#[test]
fn concurrent_log_appends_are_unioned_without_conflict_markers() {
    if skip_without_git() {
        return;
    }
    let p = pair(|a| write_page(a, "wiki/log.md", "# Log\nbase\n"));
    for (root, line) in [(&p.a_root, "from A\n"), (&p.b_root, "from B\n")] {
        fs::OpenOptions::new()
            .append(true)
            .open(root.join("wiki/log.md"))
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
    }
    p.a.sync().run().unwrap();
    p.b.sync().run().unwrap();

    let log = fs::read_to_string(p.b_root.join("wiki/log.md")).unwrap();
    assert!(log.contains("from A") && log.contains("from B"));
    assert!(!log.contains("<<<<<<<") && !log.contains(">>>>>>>"));
    assert!(matches!(p.b.sync().status(), SyncStatus::Idle { .. }));
    assert_clean(&p.a_root);
    assert_clean(&p.b_root);
}

#[test]
fn index_conflict_is_rebuilt_after_remote_pages_merge() {
    if skip_without_git() {
        return;
    }
    let p = pair(|a| write_page(a, "wiki/index.md", "# Index\n"));
    write_page(&p.a, "wiki/index.md", "# Index\nA entry\n");
    write_page(&p.a, "wiki/from-a.md", "# From A\n");
    write_page(&p.b, "wiki/index.md", "# Index\nB entry\n");
    write_page(&p.b, "wiki/from-b.md", "# From B\n");
    p.a.sync().run().unwrap();
    p.b.sync().run().unwrap();

    let index = fs::read_to_string(p.b_root.join("wiki/index.md")).unwrap();
    assert!(!index.contains("<<<<<<<") && !index.contains(">>>>>>>"));
    // The derived index is regenerated after the merge and lists both sides.
    assert!(
        index.contains("from-a") && index.contains("from-b"),
        "{index}"
    );
    assert!(p.b.files().exists("wiki/from-a.md").unwrap());
    assert!(p.b.files().exists("wiki/from-b.md").unwrap());
    assert_clean(&p.b_root);
}

#[test]
fn delete_modify_conflict_keeps_the_modified_page() {
    if skip_without_git() {
        return;
    }
    let p = pair(|a| write_page(a, "wiki/delete-modify.md", "# Keep Edited\nbase\n"));
    p.a.files().delete("wiki/delete-modify.md").unwrap();
    write_page(&p.b, "wiki/delete-modify.md", "# Keep Edited\nB edit\n");
    p.a.sync().run().unwrap();
    p.b.sync().run().unwrap();

    assert_eq!(
        p.b.files().read("wiki/delete-modify.md").unwrap().content,
        "# Keep Edited\nB edit\n"
    );
    assert!(matches!(p.b.sync().status(), SyncStatus::Idle { .. }));
    assert_clean(&p.a_root);
    assert_clean(&p.b_root);
}

#[test]
fn sync_ignores_search_projection_and_lock_file() {
    if skip_without_git() {
        return;
    }
    let p = pair(|_| {});
    fs::create_dir_all(p.a_root.join(".wiki")).unwrap();
    fs::write(p.a_root.join(".wiki/index.sqlite"), "x").unwrap();
    p.a.sync().run().unwrap();
    let files = String::from_utf8(git(&p.a_root, &["ls-files"]).stdout).unwrap();
    assert!(
        !files
            .lines()
            .any(|path| path == ".wiki/index.sqlite" || path == ".wiki.lock")
    );
}

#[test]
fn oversized_markdown_is_rejected_before_creating_a_commit() {
    if skip_without_git() {
        return;
    }
    let p = pair(|_| {});
    let mut cfg = config(p.remote.to_string_lossy().into_owned());
    cfg.max_file_bytes = 64 * 1024;
    p.a.sync().configure(cfg).unwrap();
    let before = String::from_utf8(git(&p.a_root, &["rev-parse", "HEAD"]).stdout).unwrap();
    write_page(
        &p.a,
        "wiki/too-large.md",
        &format!("# Big\n{}", "x".repeat(70 * 1024)),
    );
    let error = p.a.sync().run().unwrap_err();
    assert!(
        matches!(error, SyncError::FileTooLarge { .. }),
        "unexpected error: {error:?}"
    );
    let after = String::from_utf8(git(&p.a_root, &["rev-parse", "HEAD"]).stdout).unwrap();
    assert_eq!(before, after);
}

#[test]
fn unchanged_oversized_tracked_file_does_not_block_small_change_sync() {
    if skip_without_git() {
        return;
    }
    let p = pair(|_| {});
    let mut cfg = config(p.remote.to_string_lossy().into_owned());
    cfg.max_file_bytes = 64 * 1024;
    p.a.sync().configure(cfg).unwrap();
    fs::write(
        p.a_root.join("wiki/legacy-large.md"),
        format!("# Existing large file\n{}", "x".repeat(70 * 1024)),
    )
    .unwrap();
    git(&p.a_root, &["add", "wiki/legacy-large.md"]);
    git(
        &p.a_root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "existing large file",
        ],
    );
    write_page(&p.a, "wiki/small-change.md", "# Small change\n");

    let report = p.a.sync().run().unwrap();
    assert!(report.committed >= 1);
    assert!(report.pushed);
}
