use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Condvar, Mutex},
};

use tokio::{runtime::Handle, sync::watch};

use super::{BlockStatus, Reader, Refresh, Shared, Source, State, stop, wake_workers, worker};

const WORKERS: usize = 4;

pub(in crate::player) struct Buffer {
    shared: Arc<Shared>,
}

impl Buffer {
    pub(in crate::player) fn new(
        rt: &Handle,
        client: reqwest::Client,
        source: Source,
        user_agent: String,
        refresh: Option<Refresh>,
        head_only: bool,
    ) -> Self {
        let block_count = source.block_count();
        let (wake, receiver) = watch::channel(0);
        let shared = Arc::new(Shared {
            client,
            user_agent,
            refresh,
            state: Mutex::new(State {
                source,
                revision: 0,
                refreshes: 0,
                blocks: vec![BlockStatus::Missing; block_count],
                reader_waiting: BTreeMap::new(),
                readers: BTreeMap::new(),
                next_reader: 0,
                head_only,
                stopped: false,
                refused: false,
            }),
            changed: Condvar::new(),
            wake,
            abort_handles: Mutex::new(Vec::new()),
        });

        for _ in 0..WORKERS {
            let worker_shared = Arc::clone(&shared);
            let worker_receiver = receiver.clone();
            let task = rt.spawn(worker::run(worker_shared, worker_receiver));
            shared
                .abort_handles
                .lock()
                .unwrap()
                .push(task.abort_handle());
        }
        wake_workers(&shared);

        Self { shared }
    }

    pub(in crate::player) fn reader(&self) -> io::Result<Reader> {
        let mut state = self.shared.state.lock().unwrap();
        if state.stopped {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "buffer stopped"));
        }
        let id = state.next_reader;
        state.next_reader += 1;
        state.readers.insert(id, 0);
        drop(state);
        Ok(Reader::new(Arc::clone(&self.shared), id))
    }

    pub(in crate::player) fn is_refused(&self) -> bool {
        self.shared.state.lock().unwrap().refused
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        stop(&self.shared);
    }
}
