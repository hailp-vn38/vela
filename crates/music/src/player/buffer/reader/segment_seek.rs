use std::io;

use super::{Reader, prune_window};
use crate::player::buffer::{BlockStatus, Source, wake_workers};

impl Reader {
    pub(in crate::player) fn seek_segment(&mut self, index: usize) -> io::Result<u64> {
        loop {
            let mut state = self.shared.state.lock().unwrap();
            let segment_count = match &state.source {
                Source::Segments(urls) => urls.len(),
                Source::File(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "buffer does not contain segments",
                    ));
                }
            };
            if index > segment_count {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "segment index outside stream",
                ));
            }

            let mut position = 0u64;
            let mut missing = None;
            for segment in 0..index {
                match &state.blocks[segment] {
                    BlockStatus::Ready(bytes) => position += bytes.len() as u64,
                    BlockStatus::Failed(message) => {
                        return Err(io::Error::other(message.clone()));
                    }
                    BlockStatus::Missing | BlockStatus::Loading => {
                        missing = Some(segment);
                        break;
                    }
                }
            }
            if let Some(segment) = missing {
                state.reader_waiting.insert(self.id, segment);
                wake_workers(&self.shared);
                state = self.shared.changed.wait(state).unwrap();
                drop(state);
                continue;
            }

            self.position = position;
            state.reader_waiting.remove(&self.id);
            if index < segment_count {
                state.readers.insert(self.id, index);
            } else {
                state.readers.remove(&self.id);
            }
            prune_window(&mut state);
            drop(state);
            wake_workers(&self.shared);
            return Ok(position);
        }
    }
}
