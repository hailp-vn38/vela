//! `wiki::VaultRemote` over the `git` command line.

use super::process::{GitOutput, GitProcess};
use std::path::{Path, PathBuf};
use wiki::{GitAuthor, MergeOutcome, PushOutcome, RemoteError, VaultRemote};

pub(crate) struct ProcessGitRemote {
    pub(super) process: GitProcess,
}

impl ProcessGitRemote {
    fn run(&self, root: &Path, args: &[&str]) -> Result<GitOutput, RemoteError> {
        self.process.run(root, args, None)
    }

    fn run_as(
        &self,
        root: &Path,
        args: &[&str],
        author: Option<&GitAuthor>,
    ) -> Result<GitOutput, RemoteError> {
        self.process.run(root, args, author)
    }
}

/// How a remote branch relates to the vault history, checked before sync is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryCheck {
    /// The remote has no such branch: the first push creates it.
    Absent,
    /// The vault and the remote branch share a commit.
    Shared,
    /// The remote branch has commits the vault history does not reach.
    Unrelated,
}

impl ProcessGitRemote {
    /// Whether `branch` exists at `url`; the vault repository is not touched.
    pub(crate) fn remote_branch_exists(
        &self,
        url: &str,
        branch: &str,
    ) -> Result<bool, RemoteError> {
        let reference = format!("refs/heads/{branch}");
        let out = self.run(Path::new("."), &["ls-remote", "--heads", url, &reference])?;
        Ok(!out.text().is_empty())
    }

    /// Compares the vault history with `branch` at `url` without changing `origin`.
    pub(crate) fn history_check(
        &self,
        root: &Path,
        url: &str,
        branch: &str,
    ) -> Result<HistoryCheck, RemoteError> {
        if !self.remote_branch_exists(url, branch)? {
            return Ok(HistoryCheck::Absent);
        }
        let has_history = root.is_dir()
            && self.owns_repository(root).unwrap_or(false)
            && self
                .run(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
                .is_ok();
        if !has_history {
            return Ok(HistoryCheck::Unrelated);
        }
        let reference = format!("refs/heads/{branch}");
        self.run(root, &["fetch", "--no-tags", url, &reference])?;
        Ok(
            if self
                .run(root, &["merge-base", "HEAD", "FETCH_HEAD"])
                .is_ok()
            {
                HistoryCheck::Shared
            } else {
                HistoryCheck::Unrelated
            },
        )
    }
}

impl VaultRemote for ProcessGitRemote {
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
        let args = [
            "rm",
            "--cached",
            "-r",
            "--ignore-unmatch",
            ".wiki",
            ".wiki.lock",
        ];
        self.run(root, &args).map(|_| ())
    }

    fn switch_branch(&self, root: &Path, branch: &str) -> Result<(), RemoteError> {
        let reference = format!("refs/heads/{branch}");
        let exists = self
            .run(root, &["show-ref", "--verify", "--quiet", &reference])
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
        let reference = format!("refs/remotes/origin/{branch}");
        Ok(self
            .run(root, &["show-ref", "--verify", "--quiet", &reference])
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
            .filter_map(|part| part.parse::<u32>().ok());
        Ok((
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        ))
    }
}
