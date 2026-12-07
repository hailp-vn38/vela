use std::{collections::HashMap, sync::Mutex};

/// Per-task hand-off of the sanitized failure detail to the upstream orchestrator, which reads it
/// with `take_last_error_detail` on the same task right after `complete` returns.
///
/// Entries are keyed by task so concurrent turns never see each other's detail. A call outside a
/// tokio task shares the `None` key. `begin_call` drops any leftover from an earlier call on the
/// same task, and the map is capped so a detail the upstream never takes cannot grow it forever.
#[derive(Debug, Default)]
pub(in crate::services::task_flow) struct PendingCallDetails(
    Mutex<HashMap<(Option<tokio::task::Id>, String), String>>,
);

impl PendingCallDetails {
    const MAX_ENTRIES: usize = 256;

    pub(in crate::services::task_flow) fn begin_call(&self, provider: &str) {
        self.lock()
            .remove(&(tokio::task::try_id(), provider.to_owned()));
    }

    pub(in crate::services::task_flow) fn store_for_current_task(
        &self,
        provider: &str,
        detail: String,
    ) {
        let mut entries = self.lock();
        if entries.len() >= Self::MAX_ENTRIES {
            entries.clear();
        }
        entries.insert((tokio::task::try_id(), provider.to_owned()), detail);
    }

    pub(in crate::services::task_flow) fn take_for_current_task(
        &self,
        provider: &str,
    ) -> Option<String> {
        self.lock()
            .remove(&(tokio::task::try_id(), provider.to_owned()))
    }

    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<(Option<tokio::task::Id>, String), String>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
