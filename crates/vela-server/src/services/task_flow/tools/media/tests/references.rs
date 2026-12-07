//! Reference images: data URLs and artifact ids resolve to the bytes the media backends receive.
//! Ported from the flow crate's `media_artifacts_tests.rs`.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use orchestrator::{
    ArtifactInput, ArtifactRole, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError,
    ToolOutcome, test_support::ScriptedGateway,
};
use serde_json::{Value, json};

use super::{result_of, run_script};
use crate::services::task_flow::tools::host::host_tool_outcome;
use crate::services::task_flow::tools::media::VideoCreateTool;
use crate::services::task_flow::tools::media::image::codecs::{
    resolve_first_frame_from_args, resolve_image_references_from_args,
};
use crate::services::task_flow::tools::media::image::default_generate;
use crate::services::task_flow::tools::media::types::{
    GeneratedVideoPayload, ImageGenerationRequest, MediaBackendError, MediaCallContext,
    VideoGenerationRequest,
};
use crate::services::task_flow::tools::media::video::{
    DefaultVideoGeneratorBackend, VideoGeneratorBackend,
};

fn sample_png() -> Vec<u8> {
    default_generate(&ImageGenerationRequest {
        prompt: "ref".into(),
        title: None,
        filename: "ref.png".into(),
        format: "png".into(),
        width: 16,
        height: 16,
        svg_content: None,
        reference_images: Vec::new(),
        transparent_background: false,
    })
    .bytes
}

fn data_url(bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:image/png;base64,{b64}")
}

#[tokio::test]
async fn image_create_and_video_create_resolve_data_url_and_enforce_max_references() {
    let png = sample_png();
    let url = data_url(&png);

    let refs = resolve_image_references_from_args(None, &json!({"reference_images": [url, url]}))
        .await
        .unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].mime_type, "image/png");
    assert_eq!(refs[0].bytes, png);

    let too_many = resolve_image_references_from_args(
        None,
        &json!({"reference_images": [url, url, url, url, url]}),
    )
    .await
    .unwrap_err();
    assert_eq!(too_many.code, "TOO_MANY_REFERENCE_IMAGES");

    let first_frame = resolve_first_frame_from_args(None, &json!({"first_frame_image": url}))
        .await
        .unwrap()
        .expect("first_frame resolved");
    assert_eq!(first_frame.mime_type, "image/png");
    assert_eq!(first_frame.bytes, png);
}

/// Stores a PNG artifact, then resolves it by id through the real `ToolContext` artifact store,
/// the same path `image_create` (`reference_artifact_ids`) and `video_create`
/// (`first_frame_artifact_id`) use. Reports what it saw as text.
struct ArtifactReferenceProbe;

#[async_trait::async_trait]
impl HostTool for ArtifactReferenceProbe {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "probe_artifact_references".into(),
            description: "test".into(),
            input_schema: json!({"type": "object"}),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        let png = sample_png();
        let stored = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                "base-ref.png",
                "image/png",
                ArtifactRole::Primary,
                png.clone(),
            ))
            .await?;
        let refs = resolve_image_references_from_args(
            Some(&ctx),
            &json!({"reference_artifact_ids": [stored.id]}),
        )
        .await?;
        let first_frame = resolve_first_frame_from_args(
            Some(&ctx),
            &json!({"first_frame_artifact_id": stored.id}),
        )
        .await?
        .expect("first_frame resolved");
        let report = json!({
            "ref_count": refs.len(),
            "ref_mime": refs[0].mime_type,
            "ref_matches": refs[0].bytes == png,
            "frame_mime": first_frame.mime_type,
            "frame_matches": first_frame.bytes == png,
        });
        Ok(host_tool_outcome(&ctx, report.to_string(), Value::Null))
    }
}

#[derive(Default)]
struct RecordingVideoBackend {
    requests: Mutex<Vec<VideoGenerationRequest>>,
}

#[async_trait::async_trait]
impl VideoGeneratorBackend for RecordingVideoBackend {
    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.requests.lock().unwrap().push(req.clone());
        DefaultVideoGeneratorBackend.generate_video(req, ctx).await
    }
}

#[tokio::test]
async fn image_create_and_video_create_tools_resolve_artifact_references_end_to_end() {
    let png = sample_png();
    let recording = Arc::new(RecordingVideoBackend::default());
    let video: Arc<dyn HostTool> = Arc::new(VideoCreateTool::new(recording.clone()));

    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![
            ("probe", "probe_artifact_references", json!({})),
            (
                "vid",
                "video_create",
                json!({
                    "filename": "animated.mp4",
                    "prompt": "Make the portrait smile",
                    "duration_secs": 5,
                    "first_frame_image": data_url(&png)
                }),
            ),
        ],
    );
    gw.push_text("done");
    let results = run_script(gw, vec![Arc::new(ArtifactReferenceProbe), video]).await;

    let probe: Value =
        serde_json::from_str(result_of(&results, "probe_artifact_references")).unwrap();
    assert_eq!(
        probe,
        json!({
            "ref_count": 1,
            "ref_mime": "image/png",
            "ref_matches": true,
            "frame_mime": "image/png",
            "frame_matches": true,
        })
    );

    let requests = recording.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].prompt, "Make the portrait smile");
    let first_frame = requests[0]
        .first_frame
        .as_ref()
        .expect("first_frame passed");
    assert_eq!(first_frame.mime_type, "image/png");
    assert_eq!(first_frame.bytes, png);
}
