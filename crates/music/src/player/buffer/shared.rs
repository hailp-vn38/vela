use std::{
    collections::BTreeMap,
    sync::{Condvar, Mutex},
};

use bytes::Bytes;
use tokio::{sync::watch, task::AbortHandle};

use super::{Refresh, Source};

#[derive(Clone)]
pub(super) enum BlockStatus {
    Missing,
    Loading,
    Ready(Bytes),
    Failed(String),
}

pub(super) struct State {
    pub(super) source: Source,
    pub(super) revision: u64,
    pub(super) refreshes: usize,
    pub(super) blocks: Vec<BlockStatus>,
    pub(super) reader_waiting: BTreeMap<u64, usize>,
    pub(super) readers: BTreeMap<u64, usize>,
    pub(super) next_reader: u64,
    pub(super) head_only: bool,
    pub(super) stopped: bool,
    pub(super) refused: bool,
}

pub(super) struct Shared {
    pub(super) client: reqwest::Client,
    pub(super) user_agent: String,
    pub(super) refresh: Option<Refresh>,
    pub(super) state: Mutex<State>,
    pub(super) changed: Condvar,
    pub(super) wake: watch::Sender<u64>,
    pub(super) abort_handles: Mutex<Vec<AbortHandle>>,
}

pub(super) fn wake_workers(shared: &Shared) {
    shared
        .wake
        .send_modify(|version| *version = version.wrapping_add(1));
}

pub(super) fn stop(shared: &Shared) {
    let mut state = shared.state.lock().unwrap();
    state.stopped = true;
    drop(state);
    shared.changed.notify_all();
    cancel_workers(shared);
}

pub(super) fn cancel_workers(shared: &Shared) {
    for handle in shared.abort_handles.lock().unwrap().drain(..) {
        handle.abort();
    }
    wake_workers(shared);
}
