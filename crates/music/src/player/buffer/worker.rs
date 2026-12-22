use std::sync::Arc;

use bytes::Bytes;
use tokio::sync::watch;

use std::time::Duration;

use super::{BlockStatus, Shared, Source, network, wake_workers};

const MAX_ATTEMPTS: usize = 6;
const BACKOFF: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];

struct Job {
    index: usize,
    range: Option<(u64, u64)>,
}

enum FetchFailure {
    Refused,
    Failed(String),
}

pub(super) async fn run(shared: Arc<Shared>, mut wake: watch::Receiver<u64>) {
    loop {
        let Some(job) = take_job(&shared) else {
            if wake.changed().await.is_err() {
                return;
            }
            continue;
        };

        let result = fetch_with_retries(&shared, &job).await;
        let mut state = shared.state.lock().unwrap();
        if state.stopped {
            return;
        }
        match result {
            Ok(bytes) if super::reader::is_in_window(&state, job.index) => {
                state.blocks[job.index] = BlockStatus::Ready(Bytes::from(bytes));
            }
            Ok(_) => state.blocks[job.index] = BlockStatus::Missing,
            Err(FetchFailure::Refused) => {
                state.refused = true;
                state.blocks[job.index] =
                    BlockStatus::Failed("stream refused after URL refreshes".into());
            }
            Err(FetchFailure::Failed(message)) => {
                state.blocks[job.index] = BlockStatus::Failed(message);
            }
        }
        drop(state);
        shared.changed.notify_all();
        wake_workers(&shared);
    }
}

fn take_job(shared: &Shared) -> Option<Job> {
    let mut state = shared.state.lock().unwrap();
    if state.stopped {
        return None;
    }
    let count = state.blocks.len();
    let requested = state
        .reader_waiting
        .values()
        .copied()
        .filter(|index| {
            *index < count
                && super::reader::is_in_window(&state, *index)
                && matches!(state.blocks[*index], BlockStatus::Missing)
        })
        .min();
    let index = requested.or_else(|| {
        (0..count).find(|index| {
            super::reader::is_in_window(&state, *index)
                && matches!(state.blocks[*index], BlockStatus::Missing)
        })
    })?;

    state.blocks[index] = BlockStatus::Loading;
    let range = state.source.file_range(index);
    Some(Job { index, range })
}

async fn fetch_with_retries(shared: &Shared, job: &Job) -> Result<Vec<u8>, FetchFailure> {
    for attempt in 0..MAX_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(BACKOFF[attempt - 1]).await;
        }

        loop {
            let (url, revision) = {
                let state = shared.state.lock().unwrap();
                if state.stopped {
                    return Err(FetchFailure::Failed("buffer stopped".into()));
                }
                let url = match &state.source {
                    Source::File(source) => source.url.clone(),
                    Source::Segments(urls) => urls[job.index].clone(),
                };
                (url, state.revision)
            };
            let result =
                network::download(&shared.client, &url, job.range, &shared.user_agent).await;
            match result {
                Ok(network::Download::Bytes(bytes, used_url)) => {
                    if let Some((start, end)) = job.range {
                        let expected = (end - start + 1) as usize;
                        if bytes.len() != expected {
                            break;
                        }
                    }
                    if used_url != url {
                        let mut state = shared.state.lock().unwrap();
                        if let Source::File(source) = &mut state.source {
                            source.url = used_url;
                            state.revision = state.revision.wrapping_add(1);
                        }
                    }
                    return Ok(bytes);
                }
                Ok(network::Download::Forbidden) => {
                    if !refresh_url(shared, revision).await {
                        return Err(FetchFailure::Refused);
                    }
                }
                Err(_) => break,
            }
        }
    }
    Err(FetchFailure::Failed(
        "range request failed after 6 attempts".into(),
    ))
}

async fn refresh_url(shared: &Shared, failed_revision: u64) -> bool {
    let Some(refresh) = &shared.refresh else {
        shared.state.lock().unwrap().refused = true;
        return false;
    };

    {
        let mut state = shared.state.lock().unwrap();
        if state.revision != failed_revision {
            return true;
        }
        if state.refreshes >= 2 {
            state.refused = true;
            return false;
        }
        state.refreshes += 1;
    }

    let updated = match refresh().await {
        Ok(updated) => updated,
        Err(_) => {
            shared.state.lock().unwrap().refused = true;
            return false;
        }
    };
    let mut state = shared.state.lock().unwrap();
    let size_matches = match &state.source {
        Source::File(current) => updated.size == current.size,
        Source::Segments(_) => false,
    };
    if !size_matches {
        state.refused = true;
        return false;
    }
    if state.revision == failed_revision {
        if let Source::File(current) = &mut state.source {
            current.url = updated.url;
        }
        state.revision = state.revision.wrapping_add(1);
    }
    true
}
