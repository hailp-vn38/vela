//! Tests for `video_create` / `video_concat`, ported from the flow crate's `media_video_tests.rs`.

use std::sync::{Arc, Mutex};

use orchestrator_agent_rs::{ArtifactRole, HostTool, ToolEffect};
use serde_json::json;

use super::*;
use crate::services::task_flow::tools::media::types::{
    GeneratedVideoClip, GeneratedVideoPayload, MediaBackendError, MediaCallContext,
    SubmittingReconciliation, VideoGenerationRequest, VideoProviderConstraints,
};

mod cancel_and_errors;
mod concat;
mod create;
mod operation_kill;
mod operation_recovery;
mod support;

use support::*;

struct MultiClipTestVideoBackend {
    constraints: Mutex<VideoProviderConstraints>,
    clip_durations: Vec<u32>,
    provider_message: Option<String>,
}

#[async_trait::async_trait]
impl VideoGeneratorBackend for MultiClipTestVideoBackend {
    fn video_constraints(&self) -> VideoProviderConstraints {
        self.constraints.lock().unwrap().clone()
    }

    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        let (width, height) = req.effective_dimensions();
        let mut clips = Vec::new();
        for (idx, &dur) in self.clip_durations.iter().enumerate() {
            let bytes = encode_minimal_mp4(
                &format!("{} [scene {}]", req.prompt, idx + 1),
                width,
                height,
                dur,
            );
            clips.push(GeneratedVideoClip {
                filename: format!("part-{}.mp4", idx + 1),
                mime_type: "video/mp4".to_string(),
                bytes,
                width,
                height,
                duration_secs: dur,
            });
        }
        let first = clips.first().cloned().unwrap();
        Ok(GeneratedVideoPayload {
            filename: req.filename.clone(),
            mime_type: "video/mp4".to_string(),
            bytes: first.bytes,
            width,
            height,
            duration_secs: self.clip_durations.iter().sum(),
            provider: "pool:muse".to_string(),
            clips,
            provider_message: self.provider_message.clone(),
        })
    }
}
