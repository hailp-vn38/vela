use orchestrator::{HostTool, test_support::ScriptedGateway};
use serde_json::json;

use super::{backend, media_tools, result_of, run_script};
use crate::services::task_flow::tools::media::TtsSynthesizeTool;
use crate::services::task_flow::tools::media::types::TtsSynthesisRequest;

#[test]
fn tts_descriptor_falls_back_to_builtin_constraints_without_provider() {
    let desc = TtsSynthesizeTool::new(backend()).descriptor();
    assert_eq!(desc.name, "tts_synthesize");
    assert!(desc.description.contains("builtin_wav_synthesizer"));
    assert!(desc.description.contains("default_voice='vi-default'"));
    assert!(desc.description.contains("Female voices: [vi-female]"));
    assert!(desc.description.contains("Male voices: [vi-male]"));
}

#[tokio::test]
async fn builtin_tts_returns_valid_wav_with_requested_voice() {
    let payload = backend()
        .synthesize_tts(&TtsSynthesisRequest {
            text: "xin chao the gioi".into(),
            filename: "Greeting.mp3".into(),
            voice: "vi-female".into(),
            language: "vi-VN".into(),
            speed: 1.0,
        })
        .await
        .unwrap();
    assert_eq!(payload.mime_type, "audio/wav");
    assert_eq!(payload.voice, "vi-female");
    assert!(payload.filename.ends_with(".wav"));
    assert_eq!(&payload.bytes[..4], b"RIFF");
    assert_eq!(payload.sample_rate_hz, 16_000);
}

#[tokio::test]
async fn tts_synthesize_publishes_audio_artifact() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![(
            "t",
            "tts_synthesize",
            json!({"text": "Xin chao", "filename": "hello.wav", "voice": "vi-male"}),
        )],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let text = result_of(&results, "tts_synthesize");
    assert!(text.contains("Synthesized TTS audio artifact 'hello.wav'"));
    assert!(text.contains("voice=vi-male"));
}

#[tokio::test]
async fn tts_synthesize_requires_text() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls("", vec![("t", "tts_synthesize", json!({"text": "  "}))]);
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    assert!(result_of(&results, "tts_synthesize").contains("Missing text for TTS synthesis"));
}
