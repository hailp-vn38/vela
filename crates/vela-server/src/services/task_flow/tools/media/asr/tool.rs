//! Tool `asr_transcribe`: transcribes `.wav` audio or `.mp4` video Task Artifacts
//! via [`CatalogMediaBackend`].

use std::sync::Arc;

use orchestrator_agent_rs::{
    HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use super::audio_io::{
    extract_wav_from_mp4_bytes, format_segments_as_srt, inspect_mp4_bytes, inspect_wav_bytes,
};
use super::{ASR_TRANSCRIBE_TOOL, CODE_ASR_UNSUPPORTED_AUDIO};
use crate::services::task_flow::agent_settings::CatalogMediaBackend;
use crate::services::task_flow::tools::media::types::{
    AsrTranscriptionRequest, TranscribedAudioSegment,
};
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

/// Tool `asr_transcribe` (`HostTool`): transcribes a `.wav` / `.mp4` Task Artifact.
pub struct AsrTranscribeTool {
    pub backend: Arc<CatalogMediaBackend>,
}

impl AsrTranscribeTool {
    pub fn new(backend: Arc<CatalogMediaBackend>) -> Self {
        Self { backend }
    }
}

#[async_trait::async_trait]
impl HostTool for AsrTranscribeTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: ASR_TRANSCRIBE_TOOL.to_string(),
            description: "Transcribe spoken audio from a `.wav` audio or `.mp4` video Task Artifact (`artifact_id`) in the current Task's ArtifactStore into text, timed subtitle `segments` (`index`, `start_ms`, `end_ms`, `text`), and SubRip `srt` using the configured ASR provider.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["artifact_id"],
                "additionalProperties": false,
                "properties": {
                    "artifact_id": {
                        "type": "string",
                        "description": "Artifact ID (e.g. 'art-...') of the .wav audio or .mp4 video file in the current Task's ArtifactStore."
                    },
                    "language": {
                        "type": "string",
                        "description": "Optional ISO language code hint (e.g. 'vi', 'en')."
                    }
                }
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let artifact_id = args
            .get("artifact_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Missing or empty artifact_id"))?;
        let language = args
            .get("language")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let reader = ctx.artifacts().open(artifact_id).await?;
        let raw_bytes = reader
            .read_all()
            .await
            .map_err(|e| host_tool_err("ARTIFACT_INTEGRITY", e.to_string()))?;

        let (wav_bytes, header) = match inspect_wav_bytes(&raw_bytes) {
            Ok(h) => (raw_bytes, h),
            Err(wav_err) => {
                if inspect_mp4_bytes(&raw_bytes).is_ok() {
                    let extracted = extract_wav_from_mp4_bytes(&raw_bytes).await.map_err(|e| {
                        host_tool_err(
                            CODE_ASR_UNSUPPORTED_AUDIO,
                            format!(
                                "Artifact '{artifact_id}' is an .mp4 file without a readable audio track: {e}"
                            ),
                        )
                    })?;
                    let h = inspect_wav_bytes(&extracted).map_err(|e| {
                        host_tool_err(
                            CODE_ASR_UNSUPPORTED_AUDIO,
                            format!(
                                "Extracted WAV from MP4 artifact '{artifact_id}' is invalid: {e}"
                            ),
                        )
                    })?;
                    (extracted, h)
                } else {
                    return Err(host_tool_err(
                        CODE_ASR_UNSUPPORTED_AUDIO,
                        format!(
                            "Artifact '{artifact_id}' is not a valid .wav audio or .mp4 video file: {wav_err}"
                        ),
                    ));
                }
            }
        };

        let req = AsrTranscriptionRequest {
            wav_bytes,
            header,
            language: language.clone(),
        };
        let transcribed = self
            .backend
            .transcribe_asr(&req)
            .await
            .map_err(|e| host_tool_err("ASR_TRANSCRIPTION_FAILED", e))?;

        let effective_segments: Vec<TranscribedAudioSegment> = if !transcribed.segments.is_empty() {
            transcribed
                .segments
                .into_iter()
                .filter(|s| !s.text.trim().is_empty())
                .collect()
        } else if !transcribed.text.trim().is_empty() {
            vec![TranscribedAudioSegment {
                start_ms: 0,
                end_ms: transcribed.duration_ms.max(1),
                text: transcribed.text.trim().to_string(),
            }]
        } else {
            Vec::new()
        };

        let indexed_segments: Vec<Value> = effective_segments
            .iter()
            .enumerate()
            .map(|(idx, seg)| {
                json!({
                    "index": idx + 1,
                    "start_ms": seg.start_ms,
                    "end_ms": seg.end_ms.max(seg.start_ms + 1),
                    "text": seg.text.trim(),
                })
            })
            .collect();
        let srt = format_segments_as_srt(&effective_segments);

        let payload = json!({
            "status": "ok",
            "artifact_id": artifact_id,
            "transcript_text": transcribed.text,
            "language": transcribed.language.or(language),
            "duration_ms": transcribed.duration_ms,
            "sample_rate": transcribed.sample_rate,
            "channels": transcribed.channels,
            "provider_id": transcribed.provider_id,
            "model": transcribed.model,
            "segments": indexed_segments,
            "srt": srt,
        });
        let content = serde_json::to_string(&payload).unwrap_or_default();

        Ok(host_tool_outcome(&ctx, content, payload))
    }
}
