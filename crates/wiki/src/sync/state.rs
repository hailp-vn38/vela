//! Shared sync state of one `Wiki`: remote port, configuration, status, subscribers.

use super::{DisabledReason, SyncConfig, SyncErrorKind, SyncStatus, VaultRemote};
use crate::vault::VaultEvent;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

pub(crate) struct SyncState {
    pub(super) remote: Option<Arc<dyn VaultRemote>>,
    pub(super) config: Mutex<Option<SyncConfig>>,
    status: Mutex<SyncStatus>,
    notifications: broadcast::Sender<SyncStatus>,
    /// Vault events since the last commit, used to name change origins.
    pub(super) vault_events: Mutex<broadcast::Receiver<VaultEvent>>,
    pub(super) run_lock: Mutex<()>,
}

impl SyncState {
    pub(crate) fn new(
        remote: Option<Arc<dyn VaultRemote>>,
        vault_events: broadcast::Receiver<VaultEvent>,
    ) -> Self {
        let (notifications, _) = broadcast::channel(32);
        Self {
            remote,
            config: Mutex::new(None),
            status: Mutex::new(SyncStatus::Disabled {
                reason: DisabledReason::NotConfigured,
            }),
            notifications,
            vault_events: Mutex::new(vault_events),
            run_lock: Mutex::new(()),
        }
    }

    pub(super) fn status(&self) -> SyncStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_else(|_| SyncStatus::Error {
                kind: SyncErrorKind::Git,
                message: "sync status lock poisoned".into(),
            })
    }

    pub(super) fn set_status(&self, status: SyncStatus) {
        if let Ok(mut current) = self.status.lock() {
            *current = status.clone();
            let _ = self.notifications.send(status);
        }
    }

    pub(super) fn subscribe(&self) -> broadcast::Receiver<SyncStatus> {
        self.notifications.subscribe()
    }

    pub(super) fn config(&self) -> Option<SyncConfig> {
        self.config.lock().ok().and_then(|config| config.clone())
    }
}
