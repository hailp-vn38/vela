use std::{future::Future, pin::Pin, sync::Arc};

use reqwest::Url;

pub(super) const FIRST_BLOCK_SIZE: u64 = 64 * 1024;
pub(super) const BLOCK_SIZE: u64 = 256 * 1024;
const WINDOW_THRESHOLD: u64 = 40 * 1024 * 1024;

pub(in crate::player) type RefreshFuture =
    Pin<Box<dyn Future<Output = Result<FileSource, String>> + Send>>;
pub(in crate::player) type Refresh = Arc<dyn Fn() -> RefreshFuture + Send + Sync>;

#[derive(Clone, Debug)]
pub(in crate::player) struct FileSource {
    pub(in crate::player) url: Url,
    pub(in crate::player) size: u64,
}

#[derive(Clone, Debug)]
pub(in crate::player) enum Source {
    File(FileSource),
    Segments(Vec<Url>),
}

impl Source {
    pub(super) fn block_count(&self) -> usize {
        match self {
            Self::File(source) if source.size > 0 => {
                let remaining = source.size.saturating_sub(FIRST_BLOCK_SIZE);
                1 + remaining.div_ceil(BLOCK_SIZE) as usize
            }
            Self::File(_) => 0,
            Self::Segments(urls) => urls.len(),
        }
    }

    pub(super) fn file_range(&self, index: usize) -> Option<(u64, u64)> {
        let Self::File(source) = self else {
            return None;
        };
        let start = if index == 0 {
            0
        } else {
            FIRST_BLOCK_SIZE + (index as u64 - 1) * BLOCK_SIZE
        };
        (start < source.size).then(|| {
            let block_size = if index == 0 {
                FIRST_BLOCK_SIZE
            } else {
                BLOCK_SIZE
            };
            (start, (start + block_size).min(source.size) - 1)
        })
    }

    pub(super) fn is_large_file(&self) -> bool {
        matches!(self, Self::File(source) if source.size > WINDOW_THRESHOLD)
    }
}
