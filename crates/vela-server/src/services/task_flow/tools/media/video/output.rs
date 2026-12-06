//! Stores the clips a backend returned, merges multi-clip results and commits the operation.

use std::path::PathBuf;

use orchestrator_agent_rs::{
    ArtifactInput, ArtifactRole, OperationUpdate, ToolContext, ToolError, ToolOperationStatus,
    ToolOutcome,
};
use serde_json::{Value, json};

use super::backend::normalize_video_stem;
use super::concat_backend::{VideoConcatBackend, VideoConcatInputClip, VideoConcatRequest};
use super::inspect_mp4_duration_secs;
use super::journal::journal_outcome_unknown;
use crate::services::task_flow::tools::media::mirror_artifact_to_dir;
use crate::services::task_flow::tools::media::types::{
    GeneratedVideoPayload, VideoGenerationRequest,
};
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

/// Video ngắn hơn yêu cầu tối đa chừng này (nửa một clip 10s) vẫn được coi là hoàn tất.
const VIDEO_DURATION_TOLERANCE_SECS: u32 = 5;

/// Where and how a finished generation is persisted.
pub(super) struct VideoSink<'a> {
    pub output_dir: Option<&'a PathBuf>,
    pub concat_backend: &'a dyn VideoConcatBackend,
    pub requested_role: ArtifactRole,
}

pub(super) async fn store_and_commit(
    ctx: &ToolContext,
    sink: &VideoSink<'_>,
    req: &VideoGenerationRequest,
    mut generated: GeneratedVideoPayload,
) -> Result<ToolOutcome, ToolError> {
    let VideoSink {
        output_dir,
        concat_backend,
        requested_role,
    } = *sink;
    let filename = req.filename.as_str();
    let duration_secs = req.duration_secs;
    let has_op_store = ctx.operation().is_available();
    let clips = generated.take_effective_clips();
    let is_multi_clip = clips.len() > 1;
    let safe_stem = normalize_video_stem(filename, "video");

    let mut artifact_ids = Vec::with_capacity(clips.len() + usize::from(is_multi_clip));
    let mut clip_entries = Vec::with_capacity(clips.len());
    let mut concat_inputs = Vec::with_capacity(if is_multi_clip { clips.len() } else { 0 });
    let mut total_duration_secs: u32 = 0;
    let mut duration_measurable = true;
    let mut first_artifact = None;
    let mut first_mirrored_path = None;

    for (idx, clip) in clips.into_iter().enumerate() {
        let clip_filename = if is_multi_clip {
            format!("{safe_stem}-part-{}.mp4", idx + 1)
        } else if clip.filename.trim().is_empty() {
            format!("{safe_stem}.mp4")
        } else {
            clip.filename
        };
        let clip_role = if is_multi_clip {
            ArtifactRole::Intermediate
        } else {
            requested_role
        };
        let clip_duration = match inspect_mp4_duration_secs(&clip.bytes) {
            Some(d) => d,
            None => {
                duration_measurable = false;
                clip.duration_secs
            }
        };
        total_duration_secs = total_duration_secs.saturating_add(clip_duration);

        let mirrored_path = mirror_artifact_to_dir(output_dir, &clip_filename, &clip.bytes);
        if idx == 0 {
            first_mirrored_path = mirrored_path.clone();
        }

        let concat_bytes = if is_multi_clip {
            Some(clip.bytes.clone())
        } else {
            None
        };

        let artifact = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                &clip_filename,
                &clip.mime_type,
                clip_role,
                clip.bytes,
            ))
            .await?;

        if let Some(bytes) = concat_bytes {
            concat_inputs.push(VideoConcatInputClip {
                artifact_id: artifact.id.clone(),
                filename: artifact.name.clone(),
                bytes,
                duration_secs: clip_duration,
            });
        }

        artifact_ids.push(artifact.id.clone());
        clip_entries.push(json!({
            "index": idx + 1,
            "artifact_id": artifact.id,
            "filename": artifact.name,
            "mime_type": artifact.mime_type,
            "size_bytes": artifact.size_bytes,
            "sha256": artifact.sha256,
            "width": clip.width,
            "height": clip.height,
            "duration_secs": clip_duration,
            "role": if clip_role == ArtifactRole::Intermediate { "intermediate" } else { "primary" },
            "path": mirrored_path,
        }));
        if idx == 0 {
            first_artifact = Some(artifact);
        }
    }

    let mut primary = first_artifact
        .ok_or_else(|| host_tool_err("VIDEO_GENERATION_FAILED", "No video clips returned"))?;
    let mut primary_mirrored_path = first_mirrored_path;
    let mut requires_concat = false;
    let mut intermediate_artifact_ids = Vec::new();

    if is_multi_clip {
        let concat_req = VideoConcatRequest {
            filename: format!("{safe_stem}.mp4"),
            title: req.title.clone(),
            clips: concat_inputs,
        };
        match concat_backend.concat_videos(&concat_req).await {
            Ok(merged) => {
                primary_mirrored_path =
                    mirror_artifact_to_dir(output_dir, &merged.filename, &merged.bytes);
                if let Some(merged_dur) = inspect_mp4_duration_secs(&merged.bytes) {
                    duration_measurable = true;
                    total_duration_secs = merged_dur.max(total_duration_secs);
                } else {
                    total_duration_secs = merged.duration_secs.max(total_duration_secs);
                }
                let merged_art = ctx
                    .artifacts()
                    .put(ArtifactInput::from_bytes(
                        &merged.filename,
                        &merged.mime_type,
                        requested_role,
                        merged.bytes,
                    ))
                    .await?;
                intermediate_artifact_ids =
                    std::mem::replace(&mut artifact_ids, vec![merged_art.id.clone()]);
                primary = merged_art;
            }
            Err(_) => {
                requires_concat = true;
                intermediate_artifact_ids = artifact_ids.clone();
            }
        }
    }

    let msg_suffix = generated
        .provider_message
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|m| format!("\nProvider message:\n{m}"))
        .unwrap_or_default();
    let summary = if requires_concat {
        format!(
            "Created {} intermediate video clip artifacts ({}s total, requested {}s): {:?}. Automatic concatenation failed; delegate to `media_processor` (`video_concat`) with `video_artifact_ids` in order to merge them into a single primary MP4 video artifact.{msg_suffix}",
            clip_entries.len(),
            total_duration_secs,
            duration_secs,
            intermediate_artifact_ids
        )
    } else if is_multi_clip {
        format!(
            "Created and merged {} video clips into primary video artifact '{}' (id={}, mime={}, duration_secs={}, bytes={}, intermediate_clips={:?}){msg_suffix}",
            clip_entries.len(),
            primary.name,
            primary.id,
            primary.mime_type,
            total_duration_secs,
            primary.size_bytes,
            intermediate_artifact_ids
        )
    } else {
        format!(
            "Created video artifact '{}' (id={}, mime={}, duration_secs={}, bytes={}){msg_suffix}",
            primary.name, primary.id, primary.mime_type, total_duration_secs, primary.size_bytes
        )
    };

    // The model only reads `summary`; metadata is for hosts. State completeness in the text so
    // a short video is never mistaken for a finished one.
    let complete = !requires_concat
        && duration_measurable
        && total_duration_secs.saturating_add(VIDEO_DURATION_TOLERANCE_SECS) >= duration_secs;
    let complete_status = if !requires_concat && !duration_measurable {
        "unknown"
    } else if complete {
        "true"
    } else {
        "false"
    };
    let next_action = if requires_concat {
        "concat_required"
    } else if complete {
        "none"
    } else {
        "call_again_same_job"
    };
    let summary = format!(
        "{summary}\nrequested={duration_secs}s actual={total_duration_secs}s complete={complete_status} next_action={next_action}"
    );

    let metadata = json!({
        "complete": if !requires_concat && !duration_measurable { json!("unknown") } else { json!(complete) },
        "next_action": next_action,
        "artifact_id": primary.id,
        "artifact_ids": artifact_ids,
        "intermediate_artifact_ids": intermediate_artifact_ids,
        "artifact_kind": "video",
        "filename": primary.name,
        "mime_type": primary.mime_type,
        "size_bytes": primary.size_bytes,
        "sha256": primary.sha256,
        "width": generated.width,
        "height": generated.height,
        "duration_secs": total_duration_secs,
        "total_duration_secs": total_duration_secs,
        "requested_duration_secs": duration_secs,
        "clip_count": clip_entries.len(),
        "clips": clip_entries,
        "requires_concat": requires_concat,
        "provider_message": generated.provider_message,
        "provider": generated.provider,
        "path": primary_mirrored_path
    });

    if has_op_store {
        let mut all_persisted_ids = intermediate_artifact_ids.clone();
        if let Some(ids) = metadata.get("artifact_ids").and_then(Value::as_array) {
            for id in ids.iter().filter_map(Value::as_str) {
                if !all_persisted_ids.iter().any(|x| x == id) {
                    all_persisted_ids.push(id.to_string());
                }
            }
        }
        ctx.operation()
            .advance(OperationUpdate {
                status: Some(ToolOperationStatus::Committed),
                artifact_ids_json: Some(json!(all_persisted_ids).to_string()),
                result_json: Some(
                    json!({
                        "content": summary,
                        "metadata": metadata,
                    })
                    .to_string(),
                ),
                ..Default::default()
            })
            .await
            .map_err(journal_outcome_unknown)?;
    }

    Ok(host_tool_outcome(ctx, summary, metadata))
}
