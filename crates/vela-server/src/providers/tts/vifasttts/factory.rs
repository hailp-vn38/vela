use super::ConfiguredVifasttts;

crate::providers::tts::onnx_factory::onnx_tts_factory!(
    "vifasttts_onnx",
    "ViFastTts",
    VifastttsOnnx,
    ConfiguredVifasttts
);
