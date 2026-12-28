use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;
mod segment_seek;

use super::{BLOCK_SIZE, BlockStatus, FIRST_BLOCK_SIZE, Shared, Source, State, wake_workers};
use std::sync::Arc;

const WINDOW_BEHIND: usize = 8;
const WINDOW_AHEAD: usize = 40;

pub(in crate::player) struct Reader {
    shared: Arc<Shared>,
    id: u64,
    position: u64,
}

impl Reader {
    pub(super) fn new(shared: Arc<Shared>, id: u64) -> Self {
        Self {
            shared,
            id,
            position: 0,
        }
    }
}

impl Read for Reader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }

        loop {
            let mut state = self.shared.state.lock().unwrap();
            if state.stopped {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "buffer stopped"));
            }
            state.head_only = false;
            let Some((index, offset)) = locate(&state, self.position)? else {
                return Ok(0);
            };

            match state.blocks[index].clone() {
                BlockStatus::Ready(bytes) => {
                    let count = output.len().min(bytes.len().saturating_sub(offset));
                    if count == 0 {
                        return Ok(0);
                    }
                    output[..count].copy_from_slice(&bytes[offset..offset + count]);
                    self.position += count as u64;
                    state.reader_waiting.remove(&self.id);
                    update_reader_position(&mut state, self.id, self.position);
                    prune_window(&mut state);
                    drop(state);
                    self.shared.changed.notify_all();
                    wake_workers(&self.shared);
                    return Ok(count);
                }
                BlockStatus::Failed(message) => {
                    return Err(io::Error::other(message));
                }
                BlockStatus::Missing | BlockStatus::Loading => {
                    state.head_only = false;
                    state.reader_waiting.insert(self.id, index);
                    state.readers.insert(self.id, index);
                    wake_workers(&self.shared);
                    state = self.shared.changed.wait(state).unwrap();
                    drop(state);
                }
            }
        }
    }
}

impl Seek for Reader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let mut state = self.shared.state.lock().unwrap();
        let source_size = match &state.source {
            Source::File(source) => Some(source.size),
            Source::Segments(_) => segment_size(&state),
        };
        let position = match from {
            SeekFrom::Start(position) => position,
            SeekFrom::Current(delta) => add_signed(self.position, delta)?,
            SeekFrom::End(delta) => add_signed(
                source_size.ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "segment sizes are not known")
                })?,
                delta,
            )?,
        };
        if matches!(state.source, Source::Segments(_)) {
            locate(&state, position)?;
        }
        state.head_only = false;
        self.position = position;
        if let Some((index, _)) = locate(&state, self.position)? {
            state.reader_waiting.insert(self.id, index);
            state.readers.insert(self.id, index);
        } else {
            state.reader_waiting.remove(&self.id);
            update_reader_position(&mut state, self.id, self.position);
        }
        prune_window(&mut state);
        drop(state);
        wake_workers(&self.shared);
        Ok(position)
    }
}

impl MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        match &self.shared.state.lock().unwrap().source {
            Source::File(source) => Some(source.size),
            Source::Segments(_) => None,
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock().unwrap();
        state.readers.remove(&self.id);
        state.reader_waiting.remove(&self.id);
        if state.readers.is_empty() {
            state.stopped = true;
            drop(state);
            self.shared.changed.notify_all();
            super::cancel_workers(&self.shared);
        } else {
            drop(state);
            wake_workers(&self.shared);
        }
    }
}

pub(super) fn is_in_window(state: &State, index: usize) -> bool {
    if state.head_only {
        return index < 2;
    }
    if state.readers.is_empty() {
        return false;
    }
    if !state.source.is_large_file() {
        return true;
    }
    state.readers.values().any(|reader| {
        index >= reader.saturating_sub(WINDOW_BEHIND) && index <= reader + WINDOW_AHEAD
    })
}

fn update_reader_position(state: &mut State, id: u64, position: u64) {
    let index = match &state.source {
        Source::File(source) => file_block_index(source.size, position),
        Source::Segments(_) => locate(state, position)
            .ok()
            .flatten()
            .map(|(index, _)| index),
    };
    if let Some(index) = index {
        state.readers.insert(id, index);
    }
}

fn prune_window(state: &mut State) {
    if !state.source.is_large_file() {
        return;
    }
    let count = state.blocks.len();
    for index in 0..count {
        if !is_in_window(state, index) && matches!(state.blocks[index], BlockStatus::Ready(_)) {
            state.blocks[index] = BlockStatus::Missing;
        }
    }
}

fn file_block_index(size: u64, position: u64) -> Option<usize> {
    if position >= size {
        return None;
    }
    Some(if position < FIRST_BLOCK_SIZE {
        0
    } else {
        1 + ((position - FIRST_BLOCK_SIZE) / BLOCK_SIZE) as usize
    })
}

fn locate(state: &State, position: u64) -> io::Result<Option<(usize, usize)>> {
    match &state.source {
        Source::File(source) => {
            let Some(index) = file_block_index(source.size, position) else {
                return Ok(None);
            };
            let start = if index == 0 {
                0
            } else {
                FIRST_BLOCK_SIZE + (index as u64 - 1) * BLOCK_SIZE
            };
            Ok(Some((index, (position - start) as usize)))
        }
        Source::Segments(_) => {
            let mut start = 0u64;
            for (index, status) in state.blocks.iter().enumerate() {
                match status {
                    BlockStatus::Ready(bytes) => {
                        let end = start + bytes.len() as u64;
                        if position < end {
                            return Ok(Some((index, (position - start) as usize)));
                        }
                        start = end;
                    }
                    _ if position == start => return Ok(Some((index, 0))),
                    _ => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "cannot seek past an unloaded segment",
                        ));
                    }
                }
            }
            Ok((position < start).then_some((state.blocks.len(), 0)))
        }
    }
}

fn segment_size(state: &State) -> Option<u64> {
    state
        .blocks
        .iter()
        .try_fold(0u64, |total, status| match status {
            BlockStatus::Ready(bytes) => Some(total + bytes.len() as u64),
            _ => None,
        })
}

fn add_signed(base: u64, delta: i64) -> io::Result<u64> {
    if delta >= 0 {
        base.checked_add(delta as u64)
    } else {
        base.checked_sub(delta.unsigned_abs())
    }
    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek outside stream"))
}
