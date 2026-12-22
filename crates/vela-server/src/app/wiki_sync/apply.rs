//! Starting sync at boot, and applying settings saved from the admin web.

use super::git::{self, HistoryCheck};
use super::{SettingsError, WebSyncSettings, WikiSyncService};
use crate::{app::AppState, config::WikiSyncConfig};
use std::{sync::Arc, time::Duration};
use tracing::warn;
use wiki::{DisabledReason, SyncError, SyncStatus, Wiki};

#[derive(Debug)]
pub(crate) enum ApplyError {
    /// `[wiki.sync]` in TOML enables sync, so the web may not change it.
    ManagedByConfig,
    InProgress,
    Settings(SettingsError),
    /// The remote branch has commits the vault history does not share.
    UnrelatedHistory,
    Unavailable,
    Sync(SyncError),
    Storage,
}

pub(crate) fn start_if_enabled(state: &AppState) {
    if !state.knowledge.sync.effective().enabled || state.knowledge.sync_service.get().is_some() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let _changing = state.knowledge.sync.changing.lock().await;
        let config = state.knowledge.sync.effective();
        if !config.enabled || state.knowledge.sync_service.get().is_some() {
            return;
        }
        let Some(wiki) = open_wiki(&state).await else {
            warn!("Wiki sync enabled but the Wiki could not be opened");
            return;
        };
        if let Err(error) = configure(&wiki, &config).await {
            warn!(kind = ?error.kind(), "Wiki sync configuration failed");
            return;
        }
        start(&state, wiki, &config);
    });
}

/// Validates, checks the remote history, then saves and applies the web settings.
pub(crate) async fn apply_web_settings(
    state: &AppState,
    input: WebSyncSettings,
) -> Result<SyncStatus, ApplyError> {
    let control = &state.knowledge.sync;
    if control.managed_by_config() {
        return Err(ApplyError::ManagedByConfig);
    }
    let _changing = control.changing.lock().await;
    let config = control.validate(&input).map_err(ApplyError::Settings)?;
    let existing = state.knowledge.sync_service.get().cloned();
    let slot = match &existing {
        Some(service) => Some(service.claim_sync_slot().ok_or(ApplyError::InProgress)?),
        None => None,
    };

    if !config.enabled {
        control.save(input).map_err(|_| ApplyError::Storage)?;
        control.use_auth_of(&config);
        let disabled = SyncStatus::Disabled {
            reason: DisabledReason::NotConfigured,
        };
        if let Some(service) = &existing {
            service.stop_scheduler();
            service.publish(disabled.clone());
        }
        return Ok(disabled);
    }

    let wiki = open_wiki(state).await.ok_or(ApplyError::Unavailable)?;
    let remote = control.deploy_key_remote();
    let (root, url, branch) = (
        state.config.wiki.vault_dir.clone(),
        config.remote_url.clone(),
        config.branch.clone(),
    );
    let check = blocking(move || {
        remote
            .history_check(&root, &url, &branch)
            .map_err(Into::into)
    })
    .await
    .map_err(ApplyError::Sync)?;
    if check == HistoryCheck::Unrelated {
        return Err(ApplyError::UnrelatedHistory);
    }

    control.use_auth_of(&config);
    if let Err(error) = configure(&wiki, &config).await {
        control.use_auth_of(&control.effective());
        return Err(ApplyError::Sync(error));
    }
    control.save(input).map_err(|_| ApplyError::Storage)?;
    // Release the run slot first: the restarted scheduler syncs at once.
    drop(slot);
    let service = start(state, wiki, &config);
    Ok(service.status())
}

/// Whether `branch` exists at `remote_url`, reached with the generated deploy key.
pub(crate) async fn test_remote(
    state: &AppState,
    remote_url: String,
    branch: String,
) -> Result<bool, ApplyError> {
    let control = &state.knowledge.sync;
    if control.managed_by_config() {
        return Err(ApplyError::ManagedByConfig);
    }
    let input = WebSyncSettings {
        enabled: true,
        remote_url,
        branch,
        interval_min: control.effective().interval_min,
    };
    control.validate(&input).map_err(ApplyError::Settings)?;
    let remote = control.deploy_key_remote();
    blocking(move || {
        remote
            .remote_branch_exists(&input.remote_url, &input.branch)
            .map_err(Into::into)
    })
    .await
    .map_err(ApplyError::Sync)
}

fn start(state: &AppState, wiki: Wiki, config: &WikiSyncConfig) -> Arc<WikiSyncService> {
    let service = Arc::clone(state.knowledge.sync_service.get_or_init(|| {
        WikiSyncService::new(
            wiki,
            Arc::clone(&state.knowledge.write_gate),
            state.background.orchestrator.clone(),
            state.lifecycle.stopping().clone(),
            git::COMMAND_TIMEOUT,
        )
    }));
    service.start_scheduler(
        Duration::from_secs(config.debounce_sec),
        Duration::from_secs(config.interval_min.saturating_mul(60)),
    );
    service
}

async fn configure(wiki: &Wiki, config: &WikiSyncConfig) -> Result<(), SyncError> {
    let (wiki, config) = (wiki.clone(), config.to_sync_config());
    blocking(move || wiki.sync().configure(config)).await
}

async fn open_wiki(state: &AppState) -> Option<Wiki> {
    let opener = state.clone();
    tokio::task::spawn_blocking(move || opener.get_or_init_wiki())
        .await
        .ok()
        .flatten()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SyncError> + Send + 'static,
) -> Result<T, SyncError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| SyncError::Git(format!("sync worker failed: {error}")))?
}
