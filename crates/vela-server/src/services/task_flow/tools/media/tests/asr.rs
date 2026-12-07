use orchestrator::{ModelResponse, ModelRole, ModelToolCall, test_support::ScriptedGateway};
use serde_json::json;

use super::{media_tools, run_script};
use crate::services::task_flow::tools::media::asr::audio_io::{
    WavSampleFormat, extract_wav_from_mp4_bytes, format_segments_as_srt, format_srt_timestamp,
    inspect_mp4_bytes, inspect_wav_bytes,
};
use crate::services::task_flow::tools::media::types::TranscribedAudioSegment;

fn build_pcm16_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data_len = (frames * (channels as usize) * 2) as u32;
    let mut buf = Vec::new();
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    buf.extend_from_slice(&(channels * 2).to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    buf.resize(buf.len() + data_len as usize, 0u8);
    buf
}

/// Minimal synthetic MP4 (`ftyp` + `moov/mvhd` + `mdat`), same layout the flow video generator emits.
fn minimal_mp4(prompt: &str, duration_secs: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&24u32.to_be_bytes());
    out.extend_from_slice(b"ftypisom");
    out.extend_from_slice(&512u32.to_be_bytes());
    out.extend_from_slice(b"isommp42");
    let mut mvhd = [0u8; 100];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&(duration_secs * 1000).to_be_bytes());
    let mvhd_len = 8 + mvhd.len() as u32;
    out.extend_from_slice(&(8 + mvhd_len).to_be_bytes());
    out.extend_from_slice(b"moov");
    out.extend_from_slice(&mvhd_len.to_be_bytes());
    out.extend_from_slice(b"mvhd");
    out.extend_from_slice(&mvhd);
    let payload = format!("MP4_STREAM|w=640|h=360|dur={duration_secs}s|prompt={prompt}");
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(payload.as_bytes());
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn inspect_wav_bytes_accepts_pcm16_and_rejects_truncated_inputs() {
    let info = inspect_wav_bytes(&build_pcm16_wav(16_000, 1, 16_000)).unwrap();
    assert_eq!(info.format, WavSampleFormat::Int);
    assert_eq!(info.sample_rate, 16_000);
    assert_eq!(info.bits_per_sample, 16);
    assert_eq!(info.data_bytes, 32_000);
    assert_eq!(info.duration_ms, 1_000);

    assert!(inspect_wav_bytes(b"short").is_err());
    let mut truncated = build_pcm16_wav(16_000, 1, 100);
    truncated.truncate(truncated.len() - 10);
    assert!(inspect_wav_bytes(&truncated).is_err());
}

#[tokio::test]
async fn mp4_audio_is_extracted_as_wav_for_synthetic_mp4() {
    let mp4 = minimal_mp4("Xin chào MP4", 2);
    assert_eq!(inspect_mp4_bytes(&mp4).unwrap(), 2_000);
    let wav = extract_wav_from_mp4_bytes(&mp4).await.unwrap();
    let header = inspect_wav_bytes(&wav).unwrap();
    assert_eq!(
        (header.sample_rate, header.channels, header.duration_ms),
        (16_000, 1, 2_000)
    );
    assert!(inspect_mp4_bytes(b"not-an-mp4").is_err());
}

#[test]
fn srt_rendering_uses_subrip_blocks() {
    let segments = vec![
        TranscribedAudioSegment {
            start_ms: 320,
            end_ms: 3_180,
            text: "Xin chào".into(),
        },
        TranscribedAudioSegment {
            start_ms: 3_480,
            end_ms: 6_200,
            text: "Tạm biệt".into(),
        },
    ];
    assert_eq!(format_srt_timestamp(3_661_045), "01:01:01,045");
    assert_eq!(
        format_segments_as_srt(&segments),
        "1\n00:00:00,320 --> 00:00:03,180\nXin chào\n\n2\n00:00:03,480 --> 00:00:06,200\nTạm biệt\n\n"
    );
}

/// Step 2 reads the artifact id that `artifact_create` just returned (`id=<artifact id>,`).
fn then_transcribe(gw: &ScriptedGateway, language: Option<&str>) {
    let language = language.map(str::to_owned);
    gw.push_with(move |req| {
        let last = req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == ModelRole::Tool)
            .expect("artifact_create result");
        let id = last
            .text
            .split("id=")
            .nth(1)
            .and_then(|rest| rest.split(',').next())
            .expect("artifact id")
            .to_owned();
        let mut args = json!({ "artifact_id": id });
        if let Some(lang) = &language {
            args["language"] = json!(lang);
        }
        ModelResponse {
            text: String::new(),
            finish_reason: "tool_use".into(),
            tool_calls: vec![ModelToolCall {
                id: "asr".into(),
                name: "asr_transcribe".into(),
                arguments: args,
            }],
            usage: None,
        }
    });
}

#[tokio::test]
async fn asr_transcribe_returns_segments_and_srt_for_wav_artifact() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![(
            "w",
            "artifact_create",
            json!({"filename": "a.wav", "mime_type": "audio/wav", "hex_bytes": hex(&build_pcm16_wav(16_000, 1, 8_000))}),
        )],
    );
    then_transcribe(&gw, Some("en"));
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let text = &results
        .iter()
        .rev()
        .find(|(n, _)| n == "asr_transcribe")
        .unwrap()
        .1;
    let payload: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(payload["status"], "ok");
    assert_eq!(payload["provider_id"], "builtin_wav_inspector");
    assert_eq!(payload["language"], "en");
    assert_eq!(payload["duration_ms"], 500);
    assert_eq!(payload["segments"][0]["index"], 1);
    assert!(payload["srt"].as_str().unwrap().contains("-->"));
}

#[tokio::test]
async fn asr_transcribe_reports_unsupported_audio_code() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![(
            "t",
            "artifact_create",
            json!({"filename": "n.txt", "mime_type": "text/plain", "content": "not audio"}),
        )],
    );
    then_transcribe(&gw, None);
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let text = &results
        .iter()
        .rev()
        .find(|(n, _)| n == "asr_transcribe")
        .unwrap()
        .1;
    assert!(text.contains("ASR_UNSUPPORTED_AUDIO"));
}
