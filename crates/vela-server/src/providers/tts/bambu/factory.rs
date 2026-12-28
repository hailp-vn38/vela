use super::ConfiguredBambu;

crate::providers::tts::onnx_factory::onnx_tts_factory!(
    "bambu_onnx",
    "Bambu Breeze",
    BambuOnnx,
    ConfiguredBambu
);
