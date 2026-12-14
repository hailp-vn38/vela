//! One `git` process: no prompts, own process group, killed on timeout.

use super::ssh::{SharedGitAuth, ssh_environment};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use wiki::{GitAuthor, RemoteError, SyncErrorKind};

pub(super) struct GitProcess {
    pub(super) git_path: Option<PathBuf>,
    pub(super) auth: SharedGitAuth,
    pub(super) command_timeout: Duration,
}

pub(super) struct GitOutput {
    pub(super) stdout: Vec<u8>,
}

impl GitOutput {
    pub(super) fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }

    pub(super) fn paths(&self) -> Vec<PathBuf> {
        self.stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| PathBuf::from(String::from_utf8_lossy(entry).into_owned()))
            .collect()
    }
}

impl GitProcess {
    pub(super) fn run(
        &self,
        root: &Path,
        args: &[&str],
        author: Option<&GitAuthor>,
    ) -> Result<GitOutput, RemoteError> {
        let Some(git) = &self.git_path else {
            return Err(git_missing());
        };
        let mut command = Command::new(git);
        command
            .current_dir(root)
            .arg("-c")
            .arg(format!("safe.directory={}", root.display()))
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("LC_ALL", "C")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let auth = self
            .auth
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some((ssh, global_config, no_system_config)) = ssh_environment(&auth) {
            command
                .env("GIT_SSH_COMMAND", ssh)
                .env("GIT_CONFIG_GLOBAL", global_config)
                .env("GIT_CONFIG_NOSYSTEM", no_system_config)
                .env_remove("HOME");
        }
        if let Some(author) = author {
            command
                .env("GIT_AUTHOR_NAME", &author.name)
                .env("GIT_AUTHOR_EMAIL", &author.email)
                .env("GIT_COMMITTER_NAME", &author.name)
                .env("GIT_COMMITTER_EMAIL", &author.email);
        }
        // Own process group, so a timeout can also kill ssh and other children holding the pipes.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                git_missing()
            } else {
                RemoteError::new(SyncErrorKind::Git, error.to_string())
            }
        })?;
        let stdout = read_in_thread(child.stdout.take().expect("piped stdout"));
        let stderr = read_in_thread(child.stderr.take().expect("piped stderr"));
        let started = Instant::now();
        let status = loop {
            let waited = child
                .try_wait()
                .map_err(|error| RemoteError::new(SyncErrorKind::Git, error.to_string()))?;
            if let Some(status) = waited {
                break status;
            }
            if started.elapsed() >= self.command_timeout {
                kill_process_tree(&mut child);
                let _ = child.wait();
                let _ = stdout.join();
                let _ = stderr.join();
                return Err(RemoteError::new(
                    SyncErrorKind::Timeout,
                    args.first().copied().unwrap_or("git"),
                ));
            }
            thread::sleep(Duration::from_millis(10));
        };
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        if status.success() {
            Ok(GitOutput { stdout })
        } else {
            Err(RemoteError::from_stderr(&String::from_utf8_lossy(&stderr)))
        }
    }
}

fn git_missing() -> RemoteError {
    RemoteError::new(SyncErrorKind::GitMissing, "git is not installed")
}

fn read_in_thread(mut pipe: impl std::io::Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        // The child leads its own group (process_group(0)), so -pid signals the whole tree.
        unsafe {
            libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
        }
    }
    let _ = child.kill();
}
