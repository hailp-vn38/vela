//! Own test binary: the ONNX Runtime environment, and so its threading, is fixed once per process.

use std::path::PathBuf;

use vela_server::{
    config::{OnnxRuntimeConfig, RuntimeConfig, VadInstanceConfig},
    providers::{
        VadInput, compiled_provider_adapter_registry, vad::silero::configure_onnx_threading,
    },
};

#[test]
#[ignore = "requires models/vad/silero and runtime/onnxruntime local assets"]
fn silero_runs_on_a_shared_onnx_runtime_pool_and_the_threading_stays_fixed() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Model assets resolve relative to the repository root.
    std::env::set_current_dir(&repo).expect("enter repository root");
    configure_onnx_threading(Some(2)).expect("select a shared pool before any session");

    let runtime = RuntimeConfig {
        onnx: OnnxRuntimeConfig {
            library: repo.join(if cfg!(target_os = "macos") {
                "runtime/onnxruntime/libonnxruntime.dylib"
            } else {
                "runtime/onnxruntime/libonnxruntime.so"
            }),
            shared_pool_threads: Some(2),
            ..Default::default()
        },
        ..Default::default()
    };
    let instance: VadInstanceConfig = toml::from_str("adapter = \"silero_onnx\"").unwrap();
    let provider = compiled_provider_adapter_registry()
        .vad_factory("silero_onnx")
        .unwrap()
        .build(&instance, &runtime)
        .expect("load Silero on the shared pool");

    // Two sessions run on the one pool.
    for _ in 0..2 {
        let mut session = provider.open().expect("open Silero session");
        let probability = session
            .push(VadInput {
                pcm: vec![0.0; 512],
                start_sample: 0,
            })
            .expect("infer one frame");
        assert!((0.0..=1.0).contains(&probability.probability));
    }

    assert!(configure_onnx_threading(Some(2)).is_ok());
    assert!(configure_onnx_threading(None).is_err());
}
