//! Vault-relative document paths and the guard that keeps them inside the vault.

use super::Vault;
use crate::WikiError;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Raw,
    Wiki,
    All,
}

impl Scope {
    /// Directory under the vault root; `None` for `All`.
    pub(crate) fn dir(self) -> Option<&'static str> {
        match self {
            Scope::Raw => Some("sources"),
            Scope::Wiki => Some("wiki"),
            Scope::All => None,
        }
    }
}

/// A Markdown document path such as `wiki/concepts/a.md` or `sources/x.md`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DocPath {
    scope: Scope,
    relative: PathBuf,
}

impl DocPath {
    /// Parse a vault-relative path. It must start with `sources/` or `wiki/`,
    /// contain only plain components and end in `.md`.
    pub fn parse(vault_relative: &str) -> Result<Self, WikiError> {
        let invalid = || WikiError::InvalidPath(vault_relative.to_string());
        if vault_relative.is_empty()
            || vault_relative.contains(['\\', ':', '\0'])
            || vault_relative
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || Path::new(vault_relative)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(invalid());
        }
        let (scope, rest) = if let Some(rest) = vault_relative.strip_prefix("sources/") {
            (Scope::Raw, rest)
        } else if let Some(rest) = vault_relative.strip_prefix("wiki/") {
            (Scope::Wiki, rest)
        } else {
            return Err(invalid());
        };
        let relative = PathBuf::from(rest);
        if rest.is_empty() || relative.extension().is_none_or(|ext| ext != "md") {
            return Err(invalid());
        }
        Ok(Self { scope, relative })
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Path inside its scope directory.
    pub fn relative(&self) -> &Path {
        &self.relative
    }

    pub fn vault_relative(&self) -> PathBuf {
        let dir = self.scope.dir().expect("a DocPath never has Scope::All");
        Path::new(dir).join(&self.relative)
    }

    pub fn to_vault_string(&self) -> String {
        self.vault_relative().display().to_string()
    }
}

impl Vault {
    pub(super) fn disk_path(&self, path: &DocPath) -> PathBuf {
        self.root.join(path.vault_relative())
    }

    /// Reject a target that would resolve outside its scope directory
    /// (symlinks included). The deepest existing ancestor is what gets resolved.
    pub(super) fn validate_target(&self, path: &DocPath) -> Result<(), WikiError> {
        let dir = path.scope().dir().expect("a DocPath never has Scope::All");
        let scope_dir = self.root.join(dir);
        let scope_root = match scope_dir.canonicalize() {
            Ok(scope_root) => scope_root,
            // Nothing exists yet, so nothing can escape.
            Err(_) if std::fs::symlink_metadata(&scope_dir).is_err() => return Ok(()),
            // Something is there but does not resolve, e.g. a dangling symlink.
            Err(_) => return Err(WikiError::InvalidPath(path.to_vault_string())),
        };
        let mut probe = self.disk_path(path);
        while !probe.exists() {
            let Some(up) = probe.parent() else { break };
            probe = up.to_path_buf();
        }
        let canonical = probe.canonicalize().map_err(WikiError::io)?;
        if canonical.starts_with(scope_root) {
            Ok(())
        } else {
            Err(WikiError::InvalidPath(path.to_vault_string()))
        }
    }
}
