//! A real `git` and a bare remote: a page written in vault A reaches vault B.

use super::tests::open_wiki;
use super::*;
use std::process::Command;
use wiki::{GitAuthor, SyncConfig};

fn config(remote: &std::path::Path) -> SyncConfig {
    SyncConfig {
        remote_url: Some(remote.display().to_string()),
        branch: "main".into(),
        author: Some(GitAuthor {
            name: "Vela".into(),
            email: "vela@example.invalid".into(),
        }),
        ..SyncConfig::default()
    }
}

#[test]
fn page_written_in_one_vault_is_pulled_by_another() {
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

    let make = |name: &str| {
        let remote = ProcessGitRemote::with_git_path(
            Some(git.clone()),
            GitAuth::System,
            COMMAND_TIMEOUT,
        );
        open_wiki(&temp.path().join(name), remote)
    };
    let a = make("vault-a");
    let b = make("vault-b");
    a.sync().configure(config(&bare)).unwrap();
    b.sync().configure(config(&bare)).unwrap();

    a.files()
        .write("wiki/entities/shared.md", "# Shared\n\nWritten in A.\n", None)
        .unwrap();
    let pushed = a.sync().run().unwrap();
    assert!(pushed.pushed);
    b.sync().run().unwrap();

    let page = b.files().read("wiki/entities/shared.md").unwrap();
    assert!(page.content.contains("Written in A."));
}
