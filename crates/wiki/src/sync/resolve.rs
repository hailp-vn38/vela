//! Fetch, merge and conflict resolution of Markdown pages over the port.

use super::merge::{conflict_copy_path, doc_path_for, safe_filename_part, utc_date};
use super::text::hostname;
use super::{GitAuthor, MergeOutcome, SyncConfig, SyncError, VaultRemote};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// One sync pass over a vault root, holding the vault's write gate.
pub(super) struct Pass<'a> {
    pub(super) remote: &'a dyn VaultRemote,
    pub(super) root: &'a Path,
    pub(super) config: &'a SyncConfig,
}

fn io(error: std::io::Error) -> SyncError {
    SyncError::Git(error.to_string())
}

impl Pass<'_> {
    pub(super) fn author(&self) -> Option<&GitAuthor> {
        self.config.author.as_ref()
    }

    /// Returns pages changed by the merge and the conflict copies it created.
    pub(super) fn fetch_merge(&self) -> Result<(Vec<String>, Vec<String>), SyncError> {
        let branch = &self.config.branch;
        let old = self.remote.head(self.root)?;
        self.remote.fetch(self.root, branch)?;
        let mut copies = Vec::new();
        if self.remote.has_remote_branch(self.root, branch)?
            && let MergeOutcome::Conflicted(unmerged) =
                self.remote.merge(self.root, branch, self.author())?
        {
            copies = self.resolve(&unmerged)?;
        }
        let changed = self.remote.changed_since(self.root, &old)?;
        Ok((
            changed
                .iter()
                .filter_map(|path| doc_path_for(path))
                .collect(),
            copies,
        ))
    }

    fn resolve(&self, unmerged: &[PathBuf]) -> Result<Vec<String>, SyncError> {
        let mut created = Vec::new();
        let result = self.resolve_each(unmerged, &mut created);
        if result.is_err() {
            let _ = self.remote.abort_merge(self.root);
            for path in created {
                let _ = fs::remove_file(self.root.join(path));
            }
        }
        result
    }

    fn resolve_each(
        &self,
        unmerged: &[PathBuf],
        created: &mut Vec<PathBuf>,
    ) -> Result<Vec<String>, SyncError> {
        let mut copies = Vec::new();
        let host = self.remote_host();
        let date = utc_date(SystemTime::now());
        for relative in unmerged {
            let ours = self.remote.merge_stage(self.root, 2, relative)?;
            let theirs = self.remote.merge_stage(self.root, 3, relative)?;
            let target = self.root.join(relative);
            if relative == Path::new("wiki/log.md") {
                let mut merged = ours.unwrap_or_default();
                if !merged.is_empty() && !merged.ends_with(b"\n") {
                    merged.push(b'\n');
                }
                merged.extend(theirs.unwrap_or_default());
                fs::write(&target, merged).map_err(io)?;
            } else if relative == Path::new(".gitignore") || relative == Path::new(".gitattributes")
            {
                // Configuration files: keep every distinct line from both sides.
                let mut lines: Vec<String> = Vec::new();
                for side in [&ours, &theirs].into_iter().flatten() {
                    for line in String::from_utf8_lossy(side).lines() {
                        if !lines.iter().any(|existing| existing == line) {
                            lines.push(line.to_string());
                        }
                    }
                }
                fs::write(&target, format!("{}\n", lines.join("\n"))).map_err(io)?;
            } else if relative == Path::new("wiki/index.md") {
                // Derived file: keep ours; the index rebuild regenerates it.
                match ours {
                    Some(local) => fs::write(&target, local).map_err(io)?,
                    None if target.exists() => fs::remove_file(&target).map_err(io)?,
                    None => {}
                }
            } else {
                match (ours, theirs) {
                    (Some(local), Some(remote)) => {
                        let copy = conflict_copy_path(self.root, relative, &date, &host);
                        fs::write(self.root.join(&copy), remote).map_err(io)?;
                        created.push(copy.clone());
                        copies.extend(doc_path_for(&copy));
                        fs::write(&target, local).map_err(io)?;
                    }
                    (Some(only), None) | (None, Some(only)) => {
                        fs::write(&target, only).map_err(io)?;
                    }
                    (None, None) if target.exists() => fs::remove_file(&target).map_err(io)?,
                    (None, None) => {}
                }
            }
        }
        self.remote.finish_merge(self.root, self.author())?;
        Ok(copies)
    }

    fn remote_host(&self) -> String {
        let subject = self.remote.merge_source_subject(self.root).ok().flatten();
        let host = subject
            .as_deref()
            .and_then(|subject| subject.trim().split_once(" files from "))
            .map(|(_, host)| host)
            .filter(|host| !host.is_empty())
            .unwrap_or("remote");
        safe_filename_part(host)
    }

    pub(super) fn commit_message(&self, count: usize, origins: &str) -> String {
        format!(
            "vault: {count} files from {}\n\nOrigin: {origins}",
            hostname()
        )
    }
}
