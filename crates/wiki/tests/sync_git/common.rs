use crate::support::git_remote::GitRemote;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use wiki::{GitAuthor, Origin, SyncConfig, Wiki, WikiConfig};

pub fn git(root: &Path, args: &[&str]) -> Output {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git is installed for this test");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

pub fn config(remote: String) -> SyncConfig {
    SyncConfig {
        remote_url: Some(remote),
        author: Some(GitAuthor {
            name: "Wiki Test".into(),
            email: "wiki-test@example.invalid".into(),
        }),
        ..SyncConfig::default()
    }
}

pub fn new_bare_remote(root: &Path) -> PathBuf {
    let remote = root.join("remote.git");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "--bare", "-b", "main"]);
    remote
}

pub fn skip_without_git() -> bool {
    if Command::new("git").arg("--version").output().is_ok() {
        return false;
    }
    println!("SKIPPED: git is not installed");
    true
}

pub fn assert_clean(root: &Path) {
    let status = git(root, &["status", "--porcelain"]);
    assert!(
        status.stdout.is_empty(),
        "repository should be clean after sync: {}",
        String::from_utf8_lossy(&status.stdout)
    );
}

pub fn open_with(root: &Path, remote: GitRemote) -> Wiki {
    Wiki::builder(WikiConfig::new(root))
        .remote(Arc::new(remote))
        .open()
        .unwrap()
}

/// Open a vault at `root` and configure sync against `url`.
pub fn open_synced(root: &Path, url: &str) -> Wiki {
    let wiki = open_with(root, GitRemote::new());
    wiki.sync().configure(config(url.into())).unwrap();
    wiki
}

pub fn write_page(wiki: &Wiki, path: &str, content: &str) {
    wiki.files()
        .origin(Origin::Ui)
        .write(path, content, None)
        .unwrap();
}

/// Two vaults sharing one bare remote; B is a clone of A's first sync.
pub struct Pair {
    pub _temp: tempfile::TempDir,
    pub remote: PathBuf,
    pub a_root: PathBuf,
    pub b_root: PathBuf,
    pub a: Wiki,
    pub b: Wiki,
}

pub fn pair(seed: impl FnOnce(&Wiki)) -> Pair {
    let temp = tempfile::tempdir().unwrap();
    let remote = new_bare_remote(temp.path());
    let url = remote.to_string_lossy().into_owned();
    let a_root = temp.path().join("vault-a");
    let a = open_synced(&a_root, &url);
    seed(&a);
    a.sync().run().unwrap();
    let b_root = temp.path().join("vault-b");
    std::fs::create_dir_all(&b_root).unwrap();
    git(&b_root, &["clone", &url, "."]);
    let b = open_synced(&b_root, &url);
    Pair {
        _temp: temp,
        remote,
        a_root: a_root.canonicalize().unwrap(),
        b_root: b_root.canonicalize().unwrap(),
        a,
        b,
    }
}
