//! A real `git` and a bare remote: the history check run before sync is enabled.

use super::tests::open_wiki;
use super::*;
use std::process::Command;
use wiki::{GitAuthor, SyncConfig};

#[test]
fn history_check_accepts_a_missing_branch_or_shared_history_only() {
    let Some(git) = super::ssh::find_git(std::env::var_os("PATH").as_deref()) else {
        eprintln!("skipping: git is not installed");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let bare = temp.path().join("remote.git");
    let status = Command::new(&git)
        .args(["init", "--bare", "-b", "main"])
        .arg(&bare)
        .status()
        .unwrap();
    assert!(status.success());
    let url = bare.display().to_string();
    let remote =
        || ProcessGitRemote::with_git_path(Some(git.clone()), GitAuth::System, COMMAND_TIMEOUT);
    let vault_a = temp.path().join("vault-a");
    let vault_b = temp.path().join("vault-b");

    assert_eq!(
        remote().history_check(&vault_a, &url, "main").unwrap(),
        HistoryCheck::Absent
    );

    let a = open_wiki(&vault_a, remote());
    a.sync()
        .configure(SyncConfig {
            remote_url: Some(url.clone()),
            branch: "main".into(),
            author: Some(GitAuthor {
                name: "Vela".into(),
                email: "vela@example.invalid".into(),
            }),
            ..SyncConfig::default()
        })
        .unwrap();
    a.files()
        .write("wiki/entities/shared.md", "# Shared\n", None)
        .unwrap();
    assert!(a.sync().run().unwrap().pushed);

    assert!(remote().remote_branch_exists(&url, "main").unwrap());
    assert_eq!(
        remote().history_check(&vault_a, &url, "main").unwrap(),
        HistoryCheck::Shared
    );
    let _b = open_wiki(&vault_b, remote());
    assert_eq!(
        remote().history_check(&vault_b, &url, "main").unwrap(),
        HistoryCheck::Unrelated
    );
}
