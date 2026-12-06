use crate::common::*;
use crate::support::git_remote::GitRemote;
use std::fs;
use wiki::{DisabledReason, SyncError, SyncErrorKind, SyncStatus, is_unsafe_remote};

#[test]
fn unsafe_remote_is_rejected_and_reader_cannot_sync() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    let writer = open_with(&root, GitRemote::new());
    assert!(matches!(
        writer
            .sync()
            .configure(config("https://u:t@host/r.git".into())),
        Err(SyncError::UnsafeRemote(_))
    ));
    let reader = open_with(&root, GitRemote::new());
    reader
        .sync()
        .configure(config("https://example.invalid/r.git".into()))
        .unwrap();
    assert!(matches!(
        reader.sync().status(),
        SyncStatus::Disabled {
            reason: DisabledReason::ReadOnly
        }
    ));
    assert!(matches!(reader.sync().run(), Err(SyncError::ReadOnly)));
}

#[test]
fn initial_auth_failure_keeps_a_retryable_status_bearing_sync() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let fake_git = temp.path().join("git");
    fs::write(
        &fake_git,
        "#!/bin/sh\nfor arg in \"$@\"; do\n  if [ \"$arg\" = \"ls-remote\" ]; then echo 'fatal: Authentication failed' >&2; exit 128; fi\ndone\nexec /usr/bin/git \"$@\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&fake_git, fs::Permissions::from_mode(0o755)).unwrap();
    let wiki = open_with(
        &temp.path().join("vault"),
        GitRemote::with_binary(&fake_git),
    );
    wiki.sync()
        .configure(config("https://github.com/owner/wiki.git".into()))
        .expect("initial auth failure should preserve the configured synchronizer");
    assert!(matches!(
        wiki.sync().status(),
        SyncStatus::Error {
            kind: SyncErrorKind::Auth,
            ..
        }
    ));
}

#[test]
fn current_branch_is_available_to_restore_desktop_sync_settings() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("vault");
    fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-b", "custom-wiki"]);
    let wiki = open_with(&root, GitRemote::new());
    assert_eq!(
        wiki.sync().current_branch().unwrap().as_deref(),
        Some("custom-wiki")
    );
}

#[test]
fn initial_sync_uses_and_pushes_the_selected_custom_branch() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let remote = new_bare_remote(temp.path());
    let root = temp.path().join("vault");
    let wiki = open_with(&root, GitRemote::new());
    let mut cfg = config(remote.to_string_lossy().into_owned());
    cfg.branch = "custom-wiki".into();
    wiki.sync().configure(cfg).unwrap();

    assert_eq!(
        String::from_utf8(git(&root, &["branch", "--show-current"]).stdout)
            .unwrap()
            .trim(),
        "custom-wiki"
    );
    write_page(&wiki, "wiki/custom.md", "# Custom branch\n");
    assert!(wiki.sync().run().unwrap().pushed);
    assert!(
        git(&remote, &["show-ref", "--verify", "refs/heads/custom-wiki"])
            .status
            .success()
    );
}

#[test]
fn vault_nested_in_another_repository_gets_its_own_repository() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let remote = new_bare_remote(temp.path());
    let parent = temp.path().join("project");
    fs::create_dir_all(&parent).unwrap();
    git(&parent, &["init", "-b", "main"]);
    let root = parent.join("data").join("vault");
    let _wiki = open_synced(&root, &remote.to_string_lossy());

    assert!(root.join(".git").exists());
    assert!(
        git(&parent, &["remote"]).stdout.is_empty(),
        "the parent repository must not receive the vault remote"
    );
}

#[test]
fn refresh_status_recovers_when_a_reader_acquires_the_write_lock() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let remote = new_bare_remote(temp.path());
    let url = remote.to_string_lossy().into_owned();
    let root = temp.path().join("vault");
    let writer = open_synced(&root, &url);
    let reader = open_synced(&root, &url);
    assert!(matches!(
        reader.sync().status(),
        SyncStatus::Disabled {
            reason: DisabledReason::ReadOnly
        }
    ));

    drop(writer);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while !reader.try_acquire_write().unwrap() {
        assert!(
            std::time::Instant::now() < deadline,
            "writer lock not released"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(
        reader.sync().refresh_status().unwrap(),
        SyncStatus::Idle { .. }
    ));
}

#[test]
fn ssh_user_without_secret_is_a_safe_remote() {
    assert!(!is_unsafe_remote("ssh://git@github.com/owner/repo.git"));
    assert!(!is_unsafe_remote("git@github.com:owner/repo.git"));
    assert!(is_unsafe_remote(
        "ssh://git:secret@github.com/owner/repo.git"
    ));
    assert!(is_unsafe_remote("https://git@github.com/owner/repo.git"));
    assert!(is_unsafe_remote("https://u:t@host/r.git"));
}

#[test]
fn second_machine_with_its_own_history_merges_into_existing_remote() {
    if skip_without_git() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let remote = new_bare_remote(temp.path());
    let url = remote.to_string_lossy().into_owned();
    let a = open_synced(&temp.path().join("vault-a"), &url);
    write_page(&a, "wiki/from-a.md", "# A\n");
    a.sync().run().unwrap();

    // Vault B was initialised independently, so it shares no history with the remote.
    let b_root = temp.path().join("vault-b");
    let b = open_synced(&b_root, &url);
    write_page(&b, "wiki/from-b.md", "# B\n");
    b.sync().run().unwrap();

    for name in ["wiki/from-a.md", "wiki/from-b.md"] {
        assert!(b.files().read(name).is_ok(), "{name}");
    }
    assert_clean(&b_root);
}
