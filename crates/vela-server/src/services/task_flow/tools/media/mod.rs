//! Media `HostTool`s: `artifact_create`, `tts_synthesize`, `asr_transcribe`, `image_create`,
//! `video_create`, `video_concat`.
//! Tools call [`CatalogMediaBackend`](super::super::agent_settings::CatalogMediaBackend) directly.

use std::sync::Arc;
use std::time::Duration;

use orchestrator::{ArtifactRole, HostTool};

use super::super::agent_settings::CatalogMediaBackend;

mod artifact;
pub(crate) mod asr;
pub(crate) mod image;
mod temp_dir;
pub(crate) mod tts;
pub(crate) mod types;
pub(crate) mod video;

pub(crate) use artifact::ArtifactCreateTool;
pub(crate) use asr::AsrTranscribeTool;
pub(crate) use image::ImageCreateTool;
pub(crate) use tts::TtsSynthesizeTool;
pub(crate) use video::{VideoConcatTool, VideoCreateTool};

/// Default PNG width (matches the flow default).
pub(crate) const DEFAULT_PNG_WIDTH: u32 = 1024;
pub(crate) const DEFAULT_PNG_HEIGHT: u32 = 1024;
pub(crate) const DEFAULT_SVG_WIDTH: u32 = 1200;
pub(crate) const DEFAULT_SVG_HEIGHT: u32 = 675;
/// Max reference images per `image_create` call.
pub(crate) const MAX_IMAGE_REFERENCES: usize = 4;
/// Max bytes per reference image (10 MiB).
pub(crate) const MAX_REFERENCE_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub(crate) const IMAGE_CREATE_TIMEOUT: Duration = Duration::from_secs(600);
pub(crate) const TTS_SYNTHESIZE_TIMEOUT: Duration = Duration::from_secs(600);

pub(crate) fn parse_role(raw: Option<&str>) -> ArtifactRole {
    match raw.map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("intermediate") => ArtifactRole::Intermediate,
        _ => ArtifactRole::Primary,
    }
}

/// Builds the server media tools; their files live in the Task's `ArtifactStore`.
pub(crate) fn server_media_host_tools(
    backend: &Arc<CatalogMediaBackend>,
) -> Vec<Arc<dyn HostTool>> {
    vec![
        Arc::new(ImageCreateTool::new(Arc::clone(backend))),
        Arc::new(TtsSynthesizeTool::new(Arc::clone(backend))),
        Arc::new(ArtifactCreateTool),
        Arc::new(AsrTranscribeTool::new(Arc::clone(backend))),
        Arc::new(VideoCreateTool::new(backend.clone())),
        Arc::new(VideoConcatTool::default()),
    ]
}

#[cfg(test)]
mod tests;
