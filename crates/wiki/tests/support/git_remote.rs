//! Minimal real-git adapter for the tests: no timeout, no process-tree kill.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use wiki::{GitAuthor, MergeOutcome, PushOutcome, RemoteError, SyncErrorKind, VaultRemote};

pub struct GitRemote {
    git: PathBuf,
}

struct Out {
    stdout: Vec<u8>,
}

impl Out {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| PathBuf::from(String::from_utf8_lossy(entry).into_owned()))
            .collect()
    }
}

impl GitRemote {
    pub fn new() -> Self {
        Self::with_binary("git")
    }

    pub fn with_binary(git: impl Into<PathBuf>) -> Self {
        Self { git: git.into() }
    }

    fn run(&self, root: &Path, args: &[&str]) -> Result<Out, RemoteError> {
        self.run_as(root, args, None)
    }

    fn run_as(
        &self,
        root: &Path,
        args: &[&str],
        author: Option<&GitAuthor>,
    ) -> Result<Out, RemoteError> {
        let mut command = Command::new(&self.git);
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
        if let Some(author) = author {
            command
                .env("GIT_AUTHOR_NAME", &author.name)
                .env("GIT_AUTHOR_EMAIL", &author.email)
                .env("GIT_COMMITTER_NAME", &author.name)
                .env("GIT_COMMITTER_EMAIL", &author.email);
        }
        let output = command.output().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                RemoteError::new(SyncErrorKind::GitMissing, "git not found")
            } else {
                RemoteError::new(SyncErrorKind::Git, error.to_string())
            }
        })?;
        if output.status.success() {
            Ok(Out {
                stdout: output.stdout,
            })
        } else {
            Err(RemoteError::from_stderr(&String::from_utf8_lossy(
                &output.stderr,
            )))
        }
    }
}

impl VaultRemote for GitRemote {
    fn version(&self) -> Result<(), RemoteError> {
        self.run(Path::new("."), &["--version"]).map(|_| ())
    }
    fn current_branch(&self, root: &Path) -> Result<Option<String>, RemoteError> {
        match self.run(root, &["branch", "--show-current"]) {
            Ok(out) => Ok(Some(out.text()).filter(|branch| !branch.is_empty())),
            Err(error) if error.message.contains("not a git repository") => Ok(None),
            Err(error) => Err(error),
        }
    }
    fn remote_url(&self, root: &Path) -> Result<Option<String>, RemoteError> {
        match self.run(root, &["remote", "get-url", "origin"]) {
            Ok(out) => Ok(Some(out.text()).filter(|url| !url.is_empty())),
            Err(error)
                if error.message.contains("not a git repository")
                    || error.message.contains("No such remote") =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    fn owns_repository(&self, root: &Path) -> Result<bool, RemoteError> {
        let top = self.run(root, &["rev-parse", "--show-toplevel"])?.text();
        Ok(std::fs::canonicalize(top).ok() == std::fs::canonicalize(root).ok())
    }
    fn init(&self, root: &Path, branch: &str) -> Result<(), RemoteError> {
        self.run(root, &["init", "-b", branch]).map(|_| ())
    }
    fn set_remote(&self, root: &Path, url: &str) -> Result<(), RemoteError> {
        let verb = if self.run(root, &["remote", "get-url", "origin"]).is_ok() {
            "set-url"
        } else {
            "add"
        };
        self.run(root, &["remote", verb, "origin", url]).map(|_| ())
    }
    fn untrack_local_state(&self, root: &Path) -> Result<(), RemoteError> {
        self.run(
            root,
            &[
                "rm",
                "--cached",
                "-r",
                "--ignore-unmatch",
                ".wiki",
                ".wiki.lock",
            ],
        )
        .map(|_| ())
    }
    fn switch_branch(&self, root: &Path, branch: &str) -> Result<(), RemoteError> {
        let exists = self
            .run(
                root,
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}"),
                ],
            )
            .is_ok();
        let args: &[&str] = if exists {
            &["checkout", branch]
        } else {
            &["checkout", "-b", branch]
        };
        self.run(root, args).map(|_| ())
    }
    fn check_remote(&self, root: &Path, branch: &str) -> Result<(), RemoteError> {
        self.run(root, &["ls-remote", "--heads", "origin", branch])
            .map(|_| ())
    }
    fn changed_paths(&self, root: &Path) -> Result<Vec<PathBuf>, RemoteError> {
        let mut paths = Vec::new();
        for args in [
            &["diff", "--name-only", "-z"][..],
            &["ls-files", "--others", "--exclude-standard", "-z"],
            &["diff", "--cached", "--name-only", "-z"],
        ] {
            paths.extend(self.run(root, args)?.paths());
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
    fn stage_all(&self, root: &Path) -> Result<(), RemoteError> {
        self.run(root, &["add", "-A"]).map(|_| ())
    }
    fn staged_paths(&self, root: &Path) -> Result<Vec<PathBuf>, RemoteError> {
        Ok(self
            .run(root, &["diff", "--cached", "--name-only", "-z"])?
            .paths())
    }
    fn commit(
        &self,
        root: &Path,
        message: &str,
        author: Option<&GitAuthor>,
    ) -> Result<bool, RemoteError> {
        self.run_as(root, &["commit", "-m", message], author)
            .map(|_| true)
    }
    fn head(&self, root: &Path) -> Result<String, RemoteError> {
        Ok(self.run(root, &["rev-parse", "HEAD"])?.text())
    }
    fn fetch(&self, root: &Path, branch: &str) -> Result<(), RemoteError> {
        match self.run(root, &["fetch", "origin", branch]) {
            Err(error) if error.message.contains("couldn't find remote ref") => Ok(()),
            other => other.map(|_| ()),
        }
    }
    fn has_remote_branch(&self, root: &Path, branch: &str) -> Result<bool, RemoteError> {
        Ok(self
            .run(
                root,
                &[
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/remotes/origin/{branch}"),
                ],
            )
            .is_ok())
    }
    fn merge(
        &self,
        root: &Path,
        branch: &str,
        author: Option<&GitAuthor>,
    ) -> Result<MergeOutcome, RemoteError> {
        let theirs = format!("origin/{branch}");
        let related = self.run(root, &["merge-base", "HEAD", &theirs]).is_ok();
        let mut args = vec!["merge", "--no-edit"];
        if !related {
            args.push("--allow-unrelated-histories");
        }
        args.push(&theirs);
        let Err(error) = self.run_as(root, &args, author) else {
            return Ok(MergeOutcome::Merged);
        };
        let unmerged = self
            .run(root, &["diff", "--name-only", "--diff-filter=U", "-z"])
            .map(|out| out.paths());
        match unmerged {
            Ok(paths) if !paths.is_empty() => Ok(MergeOutcome::Conflicted(paths)),
            _ => {
                let _ = self.abort_merge(root);
                Err(error)
            }
        }
    }
    fn merge_stage(
        &self,
        root: &Path,
        stage: u8,
        path: &Path,
    ) -> Result<Option<Vec<u8>>, RemoteError> {
        let spec = format!(":{stage}:{}", path.display());
        Ok(self.run(root, &["show", &spec]).ok().map(|out| out.stdout))
    }
    fn merge_source_subject(&self, root: &Path) -> Result<Option<String>, RemoteError> {
        Ok(self
            .run(root, &["show", "-s", "--format=%s", "MERGE_HEAD"])
            .ok()
            .map(|out| out.text()))
    }
    fn finish_merge(&self, root: &Path, author: Option<&GitAuthor>) -> Result<(), RemoteError> {
        self.run(root, &["add", "-A"])?;
        self.run_as(root, &["commit", "--no-edit"], author)
            .map(|_| ())
    }
    fn abort_merge(&self, root: &Path) -> Result<(), RemoteError> {
        self.run(root, &["merge", "--abort"]).map(|_| ())
    }
    fn changed_since(&self, root: &Path, rev: &str) -> Result<Vec<PathBuf>, RemoteError> {
        Ok(self
            .run(root, &["diff", "--name-only", "-z", rev, "HEAD"])?
            .paths())
    }
    fn push(&self, root: &Path, branch: &str) -> Result<PushOutcome, RemoteError> {
        match self.run(root, &["push", "-u", "origin", branch]) {
            Ok(_) => Ok(PushOutcome::Pushed),
            Err(error) if error.message.contains("rejected") => Ok(PushOutcome::Rejected),
            Err(error) => Err(error),
        }
    }
    fn ahead_behind(&self, root: &Path, branch: &str) -> Result<(u32, u32), RemoteError> {
        let range = format!("HEAD...origin/{branch}");
        let text = self
            .run(root, &["rev-list", "--left-right", "--count", &range])?
            .text();
        let mut parts = text
            .split_whitespace()
            .filter_map(|p| p.parse::<u32>().ok());
        Ok((
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        ))
    }
}
