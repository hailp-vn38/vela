//! Sync settings: `[wiki.sync]` from TOML, or the ones the admin web saves.
//!
//! TOML with `enabled = true` manages sync and the web may only read it. Otherwise the web
//! settings, stored in the `wiki-sync` folder, apply with a key the server generated.

use super::deploy_key::DeployKey;
use super::git::{GitAuth, ProcessGitRemote, SharedGitAuth};
use crate::config::WikiSyncConfig;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};

const SETTINGS_FILE: &str = "wiki_sync_settings.json";

/// The fields the admin web edits; the rest of `[wiki.sync]` still comes from TOML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebSyncSettings {
    pub(crate) enabled: bool,
    pub(crate) remote_url: String,
    pub(crate) branch: String,
    pub(crate) interval_min: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SettingsError {
    UnsupportedRemote,
    DeployKeyMissing,
    Invalid,
}

pub(crate) struct WikiSyncControl {
    toml: WikiSyncConfig,
    dir: PathBuf,
    saved: Mutex<Option<WebSyncSettings>>,
    auth: SharedGitAuth,
    /// Serializes settings changes and key generation.
    pub(crate) changing: tokio::sync::Mutex<()>,
}

impl WikiSyncControl {
    pub(crate) fn new(toml: &WikiSyncConfig, dir: &Path) -> Self {
        let saved = if toml.enabled {
            None
        } else {
            fs::read_to_string(dir.join(SETTINGS_FILE))
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
        };
        let control = Self {
            toml: toml.clone(),
            dir: dir.to_path_buf(),
            saved: Mutex::new(saved),
            auth: Arc::new(RwLock::new(GitAuth::System)),
            changing: tokio::sync::Mutex::new(()),
        };
        control.use_auth_of(&control.effective());
        control
    }

    pub(crate) fn managed_by_config(&self) -> bool {
        self.toml.enabled
    }

    pub(crate) fn saved(&self) -> Option<WebSyncSettings> {
        self.saved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The settings sync runs with now.
    pub(crate) fn effective(&self) -> WikiSyncConfig {
        match self.saved() {
            Some(saved) => self.with(&saved),
            None => self.toml.clone(),
        }
    }

    pub(crate) fn deploy_key(&self) -> DeployKey {
        DeployKey::new(self.dir.clone())
    }

    /// The git adapter of the vault: it follows the auth these settings choose.
    pub(crate) fn remote(&self) -> ProcessGitRemote {
        ProcessGitRemote::shared(Arc::clone(&self.auth))
    }

    /// A git adapter that always uses the generated deploy key, for checks before saving.
    pub(crate) fn deploy_key_remote(&self) -> ProcessGitRemote {
        let key = self.deploy_key();
        let mut config = self.toml.clone();
        config.enabled = true;
        config.ssh_key_path = key.key_path();
        config.known_hosts_path = key.known_hosts_path();
        ProcessGitRemote::shared(Arc::new(RwLock::new(ProcessGitRemote::auth_for(&config))))
    }

    /// The full config `input` would run with, if the web may save it.
    pub(crate) fn validate(
        &self,
        input: &WebSyncSettings,
    ) -> Result<WikiSyncConfig, SettingsError> {
        if (input.enabled || !input.remote_url.is_empty())
            && github_repo(&input.remote_url).is_none()
        {
            return Err(SettingsError::UnsupportedRemote);
        }
        if input.enabled && !self.deploy_key().exists() {
            return Err(SettingsError::DeployKeyMissing);
        }
        let config = self.with(input);
        if config.valid() {
            Ok(config)
        } else {
            Err(SettingsError::Invalid)
        }
    }

    pub(super) fn save(&self, settings: WebSyncSettings) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(SETTINGS_FILE);
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_vec_pretty(&settings)?)?;
        fs::rename(&temp, &path)?;
        *self
            .saved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(settings);
        Ok(())
    }

    pub(super) fn use_auth_of(&self, config: &WikiSyncConfig) {
        *self
            .auth
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            ProcessGitRemote::auth_for(config);
    }

    fn with(&self, input: &WebSyncSettings) -> WikiSyncConfig {
        let key = self.deploy_key();
        let mut config = self.toml.clone();
        config.enabled = input.enabled;
        config.remote_url = input.remote_url.clone();
        config.branch = input.branch.clone();
        config.interval_min = input.interval_min;
        config.ssh_key_path = key.key_path();
        config.known_hosts_path = key.known_hosts_path();
        config
    }
}

/// `(owner, repo)` of a GitHub SSH remote; any other remote is refused from the web.
pub(crate) fn github_repo(url: &str) -> Option<(&str, &str)> {
    let path = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['-', '.'])
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(repo)).then_some((owner, repo))
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;

/// `wiki-sync` next to the vault: web settings and the deploy key live there.
pub(crate) fn sync_dir(vault_dir: &Path) -> PathBuf {
    vault_dir
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("wiki-sync")
}
