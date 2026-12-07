use super::ssh::{find_git, ssh_command, ssh_environment};
use super::*;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Instant};
use wiki::{
    DisabledReason, SyncConfig, SyncError, SyncErrorKind, SyncStatus, VaultRemote, Wiki,
    WikiConfig,
};

pub(super) fn open_wiki(root: &Path, remote: ProcessGitRemote) -> Wiki {
    Wiki::builder(WikiConfig::new(root))
        .remote(Arc::new(remote))
        .open()
        .expect("open wiki")
}

fn fake_git(dir: &Path, script: &str) -> PathBuf {
    let path = dir.join("git");
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn no_git_disables_sync_and_ssh_arguments_are_headless() {
    let temp = tempfile::tempdir().unwrap();
    let empty_path = temp.path().join("empty-bin");
    fs::create_dir(&empty_path).unwrap();
    assert!(find_git(Some(empty_path.as_os_str())).is_none());

    let remote = ProcessGitRemote::with_git_path(None, GitAuth::System, COMMAND_TIMEOUT);
    let wiki = open_wiki(&temp.path().join("vault"), remote);
    wiki.sync()
        .configure(SyncConfig {
            remote_url: Some("file:///tmp/unused.git".into()),
            ..SyncConfig::default()
        })
        .unwrap();
    assert!(matches!(
        wiki.sync().status(),
        SyncStatus::Disabled {
            reason: DisabledReason::NoGit
        }
    ));
    assert!(matches!(wiki.sync().run(), Err(SyncError::GitMissing)));

    let ssh = ssh_command(
        Path::new("/keys/deploy key"),
        Path::new("/keys/known hosts"),
    );
    assert!(ssh.contains("-i '/keys/deploy key'"));
    assert!(ssh.contains("-o IdentitiesOnly=yes"));
    assert!(ssh.contains("-o UserKnownHostsFile='/keys/known hosts'"));
    assert!(ssh.contains("-o StrictHostKeyChecking=yes"));
    assert!(ssh.contains("-o BatchMode=yes"));
    assert!(ssh_environment(&GitAuth::System).is_none());
}

#[test]
fn hanging_command_is_killed_after_the_timeout() {
    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("child.pid");
    let script = format!(
        "sleep 60 &\necho $! > '{}'\nwait",
        pid_file.display()
    );
    let git = fake_git(temp.path(), &script);
    let remote = ProcessGitRemote::with_git_path(
        Some(git),
        GitAuth::System,
        Duration::from_secs(2),
    );

    let started = Instant::now();
    let error = remote.version().expect_err("a hanging git must time out");

    assert_eq!(error.kind, SyncErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(10));
    let child: i32 = fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    // The whole process group is gone, not only the shell that was waiting.
    assert_eq!(unsafe { libc::kill(child, 0) }, -1);
}

#[test]
fn ssh_key_auth_reaches_the_git_environment() {
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("env.txt");
    let script = format!(
        "echo \"$GIT_SSH_COMMAND|$GIT_CONFIG_GLOBAL|$GIT_CONFIG_NOSYSTEM|${{HOME:-unset}}|$GIT_TERMINAL_PROMPT\" > '{}'",
        out.display()
    );
    let git = fake_git(temp.path(), &script);
    let auth = GitAuth::SshKey {
        key: PathBuf::from("/keys/deploy"),
        known_hosts: PathBuf::from("/keys/known_hosts"),
    };
    let remote = ProcessGitRemote::with_git_path(Some(git), auth, COMMAND_TIMEOUT);

    remote.version().unwrap();

    let seen = fs::read_to_string(&out).unwrap();
    let mut parts = seen.trim().split('|');
    assert!(parts.next().unwrap().contains("-i '/keys/deploy'"));
    assert_eq!(parts.next(), Some("/dev/null"));
    assert_eq!(parts.next(), Some("1"));
    assert_eq!(parts.next(), Some("unset"));
    assert_eq!(parts.next(), Some("0"));
}
