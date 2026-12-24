use super::ConfiguredKokoroViLite;

crate::providers::tts::onnx_factory::onnx_tts_factory!(
    "kokoro_vi_lite_onnx",
    "Kokoro Vietnamese Lite",
    KokoroViLiteOnnx,
    ConfiguredKokoroViLite
);
