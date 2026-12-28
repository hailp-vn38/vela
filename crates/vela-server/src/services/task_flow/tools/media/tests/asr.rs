use orchestrator::{ModelResponse, ModelRole, ModelToolCall, test_support::ScriptedGateway};
use serde_json::json;

use super::{media_tools, run_script};
use crate::services::task_flow::tools::media::asr::audio_io::{
    KSDATAFORMAT_SUBTYPE_TAIL, WavSampleFormat, extract_wav_from_mp4_bytes, format_segments_as_srt,
    format_srt_timestamp, inspect_mp4_bytes, inspect_wav_bytes,
};
use crate::services::task_flow::tools::media::types::TranscribedAudioSegment;
use crate::services::task_flow::tools::media::video::encode_minimal_mp4;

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

#[test]
fn inspect_wav_bytes_accepts_float32_and_extensible() {
    // Float32 stereo 48kHz with an odd-sized LIST chunk before data
    let frames = 24_000usize;
    let data_len = (frames * 2 * 4) as u32;
    let mut float_wav = Vec::new();
    float_wav.extend_from_slice(b"RIFF");
    float_wav.extend_from_slice(&(44 + 8 + 6 + data_len).to_le_bytes());
    float_wav.extend_from_slice(b"WAVE");
    float_wav.extend_from_slice(b"LIST");
    float_wav.extend_from_slice(&5u32.to_le_bytes()); // odd size 5 + 1 pad byte
    float_wav.extend_from_slice(b"INFO!");
    float_wav.push(0); // pad byte
    float_wav.extend_from_slice(b"fmt ");
    float_wav.extend_from_slice(&16u32.to_le_bytes());
    float_wav.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    float_wav.extend_from_slice(&2u16.to_le_bytes());
    float_wav.extend_from_slice(&48_000u32.to_le_bytes());
    float_wav.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
    float_wav.extend_from_slice(&8u16.to_le_bytes());
    float_wav.extend_from_slice(&32u16.to_le_bytes());
    float_wav.extend_from_slice(b"data");
    float_wav.extend_from_slice(&data_len.to_le_bytes());
    float_wav.resize(float_wav.len() + data_len as usize, 0u8);

    let f_info = inspect_wav_bytes(&float_wav).expect("valid float32 wav with odd LIST chunk");
    assert_eq!(f_info.format, WavSampleFormat::Float);
    assert_eq!(f_info.sample_rate, 48_000);
    assert_eq!(f_info.channels, 2);
    assert_eq!(f_info.bits_per_sample, 32);
    assert_eq!(f_info.duration_ms, 500);

    // WAVE_FORMAT_EXTENSIBLE (0xFFFE) with PCM subformat (1)
    let mut ext_wav = Vec::new();
    ext_wav.extend_from_slice(b"RIFF");
    ext_wav.extend_from_slice(&100u32.to_le_bytes());
    ext_wav.extend_from_slice(b"WAVE");
    ext_wav.extend_from_slice(b"fmt ");
    ext_wav.extend_from_slice(&40u32.to_le_bytes());
    ext_wav.extend_from_slice(&0xFFFEu16.to_le_bytes());
    ext_wav.extend_from_slice(&1u16.to_le_bytes());
    ext_wav.extend_from_slice(&24_000u32.to_le_bytes());
    ext_wav.extend_from_slice(&48_000u32.to_le_bytes());
    ext_wav.extend_from_slice(&2u16.to_le_bytes());
    ext_wav.extend_from_slice(&16u16.to_le_bytes());
    ext_wav.extend_from_slice(&22u16.to_le_bytes()); // cbSize
    ext_wav.extend_from_slice(&16u16.to_le_bytes()); // valid bits
    ext_wav.extend_from_slice(&4u32.to_le_bytes()); // channel mask
    ext_wav.extend_from_slice(&1u16.to_le_bytes()); // SubFormat = PCM
    ext_wav.extend_from_slice(&KSDATAFORMAT_SUBTYPE_TAIL);
    ext_wav.extend_from_slice(b"data");
    ext_wav.extend_from_slice(&4_800u32.to_le_bytes());
    ext_wav.resize(ext_wav.len() + 4_800, 0u8);

    let e_info = inspect_wav_bytes(&ext_wav).expect("valid extensible wav");
    assert_eq!(e_info.format, WavSampleFormat::Int);
    assert_eq!(e_info.sample_rate, 24_000);
    assert_eq!(e_info.duration_ms, 100);
}

#[tokio::test]
async fn mp4_audio_is_extracted_as_wav_for_synthetic_mp4() {
    let mp4 = encode_minimal_mp4("Xin chào MP4", 640, 360, 2);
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
                signature: None,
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
