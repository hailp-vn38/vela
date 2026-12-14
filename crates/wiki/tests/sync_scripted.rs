use std::sync::Arc;
use tempfile::TempDir;
use wiki::test_support::ScriptedRemote;
use wiki::{
    DisabledReason, GitAuthor, SyncConfig, SyncError, SyncErrorKind, SyncStatus, Wiki, WikiConfig,
};

fn config() -> SyncConfig {
    SyncConfig {
        remote_url: Some("https://example.invalid/wiki.git".into()),
        author: Some(GitAuthor {
            name: "Wiki Test".into(),
            email: "wiki-test@example.invalid".into(),
        }),
        ..SyncConfig::default()
    }
}

fn open_with(dir: &TempDir, remote: &Arc<ScriptedRemote>) -> Wiki {
    Wiki::builder(WikiConfig::new(dir.path()))
        .remote(remote.clone())
        .open()
        .unwrap()
}

#[test]
fn sync_without_remote_is_disabled() {
    let dir = TempDir::new().unwrap();
    let wiki = Wiki::builder(WikiConfig::new(dir.path())).open().unwrap();
    assert!(matches!(
        wiki.sync().status(),
        SyncStatus::Disabled {
            reason: DisabledReason::NotConfigured
        }
    ));
    assert!(wiki.sync().run().is_err());
}

#[test]
fn unsafe_remote_rejected_before_port_call() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    let mut cfg = config();
    cfg.remote_url = Some("https://u:t@host/r.git".into());
    assert!(matches!(
        wiki.sync().configure(cfg),
        Err(SyncError::UnsafeRemote(_))
    ));
    assert_eq!(remote.count("fetch") + remote.count("push"), 0);
}

#[test]
fn auth_error_keeps_retryable_status() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    remote.fail("check_remote", SyncErrorKind::Auth, "Authentication failed");
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    assert!(matches!(
        wiki.sync().status(),
        SyncStatus::Error {
            kind: SyncErrorKind::Auth,
            ..
        }
    ));
}

#[test]
fn run_calls_the_port_in_order() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    remote.set_changed(vec!["wiki/a.md".into()]);
    remote.take_calls();
    let report = wiki.sync().run().unwrap();
    assert_eq!(report.committed, 1);
    assert!(report.pushed);
    assert_eq!(
        remote.take_calls(),
        [
            "changed_paths",
            "stage_all",
            "staged_paths",
            "commit",
            "fetch",
            "has_remote_branch",
            "push"
        ]
    );
    assert!(matches!(wiki.sync().status(), SyncStatus::Idle { .. }));
}

#[test]
fn up_to_date_run_neither_merges_nor_pushes() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    remote.set_remote_branch(0, 0);
    remote.take_calls();
    let report = wiki.sync().run().unwrap();
    assert!(!report.pushed);
    assert_eq!(
        remote.take_calls(),
        [
            "changed_paths",
            "fetch",
            "has_remote_branch",
            "ahead_behind"
        ]
    );
}

#[test]
fn behind_remote_merges_while_holding_writers() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    remote.set_remote_branch(0, 2);
    remote.take_calls();
    let held = std::sync::atomic::AtomicUsize::new(0);
    let report = wiki
        .sync()
        .run_with(|| {
            held.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    assert_eq!(held.into_inner(), 1);
    assert!(!report.pushed, "a fast-forward leaves nothing to push");
    assert_eq!(
        remote.take_calls(),
        [
            "changed_paths",
            "fetch",
            "has_remote_branch",
            "ahead_behind",
            "changed_paths",
            "head",
            "merge",
            "changed_since"
        ]
    );
}

#[test]
fn rejected_push_is_retried_then_reported() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    remote.set_changed(vec!["wiki/a.md".into()]);
    remote.reject_pushes(2);
    assert!(wiki.sync().run().unwrap().pushed);
    assert_eq!(remote.count("push"), 3);

    remote.take_calls();
    remote.reject_pushes(3);
    assert!(wiki.sync().run().is_err());
    assert_eq!(remote.count("push"), 3);
}

#[test]
fn fetch_failure_becomes_error_status_with_kind() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let wiki = open_with(&dir, &remote);
    wiki.sync().configure(config()).unwrap();
    remote.fail("fetch", SyncErrorKind::Network, "could not resolve host");
    assert!(matches!(wiki.sync().run(), Err(SyncError::Network(_))));
    assert!(matches!(
        wiki.sync().status(),
        SyncStatus::Error {
            kind: SyncErrorKind::Network,
            ..
        }
    ));
}

#[test]
fn reader_cannot_sync() {
    let dir = TempDir::new().unwrap();
    let remote = Arc::new(ScriptedRemote::new());
    let _writer = open_with(&dir, &remote);
    let reader = open_with(&dir, &remote);
    reader.sync().configure(config()).unwrap();
    assert!(matches!(
        reader.sync().status(),
        SyncStatus::Disabled {
            reason: DisabledReason::ReadOnly
        }
    ));
    assert!(matches!(reader.sync().run(), Err(SyncError::ReadOnly)));
}
