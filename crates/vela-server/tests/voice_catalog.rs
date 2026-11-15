use vela_server::providers::tts::voice_catalog::{catalog_for_adapter, resolve_tts_voice};

#[test]
fn all_tts_voice_catalogs_keep_their_existing_public_resolution_behavior() {
    let cases = [
        (
            "vieneu",
            "vieneu_v3_turbo_fp32:hai_dang",
            "hai_dang",
            "ngoc_huyen",
            "hai_dang",
            "truc_ly",
        ),
        (
            "zerotts_onnx",
            "zerotts_default",
            "giahuy",
            "maichi",
            "giahuy",
            "baotrang",
        ),
        (
            "edge_tts",
            "vi-VN-NamMinhNeural",
            "vi-VN-NamMinhNeural",
            "vi-VN-HoaiMyNeural",
            "vi-VN-NamMinhNeural",
            "en-US-AriaNeural",
        ),
        (
            "kokoro_vi_onnx",
            "kokoro_vi_contextbox",
            "manh_dung",
            "ngoc_huyen",
            "manh_dung",
            "mai_loan",
        ),
        (
            "chillaudio_ws",
            "chillaudio_ws",
            "BV421_vivn_streaming",
            "BV421_vivn_streaming",
            "BV075_streaming",
            "BV074_streaming",
        ),
        (
            "kokoro_vi_lite_onnx",
            "kokoro_vi_lite_default",
            "duc_duy",
            "diem_trinh",
            "duc_duy",
            "diem_trinh",
        ),
        (
            "vifasttts_onnx",
            "vifasttts_small",
            "ngoc_huyen",
            "ngoc_huyen",
            "ngoc_huyen",
            "ngoc_huyen",
        ),
    ];

    for (adapter, model, default, female, male, canonical) in cases {
        let catalog = catalog_for_adapter(adapter, Some(model), Some(default));
        assert_eq!(catalog.default_voice, default, "catalog for {adapter}");
        assert_eq!(
            catalog.female_voices.first().map(String::as_str),
            Some(female),
            "female voice catalog for {adapter}"
        );
        if adapter == "vifasttts_onnx" {
            assert!(catalog.male_voices.is_empty());
        } else {
            assert_eq!(
                catalog.male_voices.first().map(String::as_str),
                Some(male),
                "male voice catalog for {adapter}"
            );
        }
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), None),
            default,
            "missing request for {adapter} uses its runtime default"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some("default")),
            default,
            "default alias for {adapter}"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some("alloy")),
            default,
            "alloy alias for local TTS adapter {adapter}"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some(canonical)),
            canonical,
            "canonical voice for {adapter}"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some("nữ")),
            female,
            "female intent for {adapter}"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some("nam")),
            male,
            "male intent for {adapter}"
        );
        assert_eq!(
            resolve_tts_voice(adapter, Some(model), Some(default), Some("unknown-voice")),
            default,
            "unknown voice for {adapter} falls back to the runtime default"
        );
    }
}

#[test]
fn vieneu_cross_family_voices_keep_gender_fallback_within_selected_model() {
    assert_eq!(
        resolve_tts_voice(
            "vieneu",
            Some("vieneu_v3_turbo_fp32:hai_dang"),
            None,
            Some("ai_han"),
        ),
        "ngoc_huyen"
    );
    assert_eq!(
        resolve_tts_voice(
            "vieneu",
            Some("vieneu_v3_nano_fp32:my_duyen"),
            None,
            Some("hai_dang"),
        ),
        "minh_quan"
    );
}

#[test]
fn adapters_without_tts_rules_keep_the_openai_voice_fallback() {
    let catalog = catalog_for_adapter("unknown_adapter", None, None);
    assert_eq!(catalog.default_voice, "alloy");
    assert_eq!(
        catalog.female_voices.first().map(String::as_str),
        Some("nova")
    );
    assert_eq!(
        catalog.male_voices.first().map(String::as_str),
        Some("onyx")
    );
    assert_eq!(
        resolve_tts_voice("unknown_adapter", None, None, Some("nữ")),
        "alloy"
    );
    assert_eq!(
        resolve_tts_voice("unknown_adapter", None, None, Some("unknown-voice")),
        "alloy"
    );
}

#[test]
fn openai_voice_selection_remains_distinct_from_local_alloy_alias() {
    assert_eq!(
        resolve_tts_voice("openai", Some("tts-1:onyx"), None, Some("alloy")),
        "alloy"
    );
    assert_eq!(
        resolve_tts_voice("openai", Some("tts-1:onyx"), None, Some("default")),
        "onyx"
    );
    assert_eq!(
        resolve_tts_voice("openai", Some("tts-1:onyx"), None, Some("female")),
        "nova"
    );
}

#[cfg(feature = "qualification-providers")]
#[test]
fn qualification_tts_catalog_keeps_its_existing_fallback_voice_behavior() {
    let catalog = catalog_for_adapter("qualification_tts", None, None);
    assert_eq!(catalog.default_voice, "alloy");
    assert_eq!(
        resolve_tts_voice("qualification_tts", None, None, Some("female")),
        "alloy"
    );
    assert_eq!(
        resolve_tts_voice("qualification_tts", None, None, Some("alloy")),
        "alloy"
    );
}
