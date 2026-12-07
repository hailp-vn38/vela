//! `video_create` and `video_concat` tools plus the MP4 helpers they share.

use std::time::Duration;

mod backend;
mod concat;
mod concat_backend;
mod create;
mod journal;
mod mp4;
mod operation;
mod output;

pub(crate) use backend::{
    DefaultVideoGeneratorBackend, VideoGeneratorBackend, normalize_video_stem,
};
#[cfg(test)]
pub(crate) use concat::VIDEO_CONCAT_TOOL;
pub(crate) use concat::VideoConcatTool;
pub(crate) use create::VideoCreateTool;
pub(crate) use journal::VideoOperationJournal;
pub(crate) use mp4::{find_iso_bmff_box, inspect_mp4_duration_secs};

#[cfg(test)]
pub(crate) use concat_backend::{ConcatenatedVideoPayload, VideoConcatBackend, VideoConcatRequest};
#[cfg(test)]
pub(crate) use mp4::encode_minimal_mp4;

pub(crate) const DEFAULT_VIDEO_WIDTH: u32 = 640;
pub(crate) const DEFAULT_VIDEO_HEIGHT: u32 = 360;
pub(crate) const VIDEO_CREATE_TIMEOUT: Duration = Duration::from_secs(1800);
pub(crate) const VIDEO_CONCAT_TIMEOUT: Duration = Duration::from_secs(600);

#[cfg(test)]
mod tests;
