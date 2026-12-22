use std::path::PathBuf;
use vela_server::{
    config::{BambuOnnxConfig, OnnxRuntimeConfig, RuntimeConfig},
    providers::tts::{
        TtsProvider, TtsSelection, TtsSynthesisRequest,
        bambu::{
            ConfiguredBambu,
            assets::{VOICES, resolve_assets_from},
        },
    },
};

#[test]
#[ignore]
fn probe() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/TTS/bambu");
    let rt = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime/onnxruntime/libonnxruntime.dylib");
    let provider = ConfiguredBambu::load(
        &BambuOnnxConfig {
            num_threads: 4,
            ..Default::default()
        },
        &RuntimeConfig {
            onnx: OnnxRuntimeConfig {
                library: rt,
                ..Default::default()
            },
            ..Default::default()
        },
        resolve_assets_from(&root).unwrap(),
    )
    .unwrap();
    let mut worker = provider.open_worker().unwrap();
    let dir = std::env::var("PROBE_DIR").unwrap();
    let texts = [
        "Dạ vâng.",
        "Được ạ!",
        "Bạn cần gì nữa không?",
        "Tôi đã bật đèn phòng khách rồi nhé",
        "Hôm nay trời nắng, nhiệt độ khoảng ba mươi độ.",
        "OK, xong rồi.",
        "Chúc bạn ngủ ngon",
    ];
    for v in VOICES {
        for (ti, t) in texts.iter().enumerate() {
            let mut s = Vec::new();
            worker
                .synthesize(
                    &TtsSynthesisRequest {
                        text: (*t).into(),
                        selection: TtsSelection::Voice {
                            voice: v.id.into(),
                            language: "vi-VN".into(),
                        },
                    },
                    &std::sync::atomic::AtomicBool::new(false),
                    &mut |pcm| {
                        s.extend_from_slice(pcm.samples());
                        Ok(())
                    },
                )
                .unwrap();
            std::fs::write(
                format!("{dir}/{}_{ti}.f32", v.id),
                s.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
            )
            .unwrap();
        }
    }
}
