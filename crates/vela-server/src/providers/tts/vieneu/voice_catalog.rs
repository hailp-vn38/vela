use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical, split_model_and_voice_spec,
};

use super::config::VieneuModel;

const TURBO_FEMALE_VOICES: &[&str] = &[
    "ngoc_huyen",
    "truc_ly",
    "mai_anh",
    "thuy_dung",
    "ngoc_tran",
    "ngoc_linh",
    "doan_trang",
    "thuc_doan",
    "my_duyen",
    "quynh_anh",
    "kim_thanh",
];
const TURBO_MALE_VOICES: &[&str] = &[
    "hai_dang",
    "thien_minh",
    "thien_tam_duc",
    "quang_son",
    "minh_duc",
    "pham_tuyen",
    "thai_son",
    "xuan_vinh",
    "thanh_binh",
    "minh_triet",
    "duc_tri",
    "adam",
    "adam_bua",
    "quoc_tuan",
];
const NANO_FEMALE_VOICES: &[&str] = &["my_duyen", "mai_anh", "truc_ly", "ai_han"];
const NANO_MALE_VOICES: &[&str] = &[
    "minh_quan",
    "adam",
    "duc_tri",
    "huu_quan",
    "xuan_tien",
    "anh_khoi",
    "manh_dung",
];
const NANO_EXCLUSIVE_VOICES: &[&str] = &[
    "minh_quan",
    "ai_han",
    "huu_quan",
    "xuan_tien",
    "anh_khoi",
    "manh_dung",
];
const TURBO_GUIDANCE: &str = "For a female voice on VieNeu v3 Turbo, choose one of the advertised female_voices (default female: 'ngoc_huyen'). For a male voice, choose one of male_voices (default male: 'hai_dang').";
const NANO_GUIDANCE: &str = "For a female voice on VieNeu v3 Nano, choose one of ['my_duyen', 'mai_anh', 'truc_ly', 'ai_han'] (default female: 'my_duyen'). For a male voice, choose one of male_voices (default male: 'minh_quan').";

pub(crate) fn resolve_vieneu_model(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VieneuModel {
    let (model_part, voice_part) = split_model_and_voice_spec(model_or_voice_spec);
    if let Some(model) = model_part {
        if let Some(parsed) = VieneuModel::parse(model) {
            return parsed;
        }
        let lower = model.to_ascii_lowercase();
        if lower.contains("nano") {
            return VieneuModel::V3NanoFp32;
        }
        if lower.contains("turbo") {
            return VieneuModel::V3TurboFp32;
        }
    }
    for candidate in [voice_part, runtime_default_voice].into_iter().flatten() {
        if match_canonical(candidate, NANO_EXCLUSIVE_VOICES).is_some() {
            return VieneuModel::V3NanoFp32;
        }
    }
    VieneuModel::V3TurboFp32
}

fn voice_lists(model: VieneuModel) -> (&'static [&'static str], &'static [&'static str]) {
    match model {
        VieneuModel::V3TurboFp32 => (TURBO_FEMALE_VOICES, TURBO_MALE_VOICES),
        VieneuModel::V3NanoFp32 => (NANO_FEMALE_VOICES, NANO_MALE_VOICES),
    }
}

pub(crate) fn match_voice(model: VieneuModel, candidate: &str) -> Option<(String, VoiceGender)> {
    let (females, males) = voice_lists(model);
    if let Some(voice) = match_canonical(candidate, females) {
        return Some((voice.to_owned(), VoiceGender::Female));
    }
    match_canonical(candidate, males).map(|voice| (voice.to_owned(), VoiceGender::Male))
}

pub(crate) fn vieneu_family_gender(candidate: &str) -> Option<VoiceGender> {
    if match_canonical(candidate, TURBO_FEMALE_VOICES).is_some()
        || match_canonical(candidate, NANO_FEMALE_VOICES).is_some()
    {
        Some(VoiceGender::Female)
    } else if match_canonical(candidate, TURBO_MALE_VOICES).is_some()
        || match_canonical(candidate, NANO_MALE_VOICES).is_some()
    {
        Some(VoiceGender::Male)
    } else {
        None
    }
}

pub(crate) fn catalog(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    let model = resolve_vieneu_model(model_or_voice_spec, runtime_default_voice);
    let (female_voices, male_voices, fallback_default, guidance) = match model {
        VieneuModel::V3TurboFp32 => (
            TURBO_FEMALE_VOICES,
            TURBO_MALE_VOICES,
            "hai_dang",
            TURBO_GUIDANCE,
        ),
        VieneuModel::V3NanoFp32 => (
            NANO_FEMALE_VOICES,
            NANO_MALE_VOICES,
            "minh_quan",
            NANO_GUIDANCE,
        ),
    };
    build_catalog(
        fallback_default,
        female_voices,
        male_voices,
        guidance,
        model_or_voice_spec,
        runtime_default_voice,
        |candidate| match_voice(model, candidate),
    )
}
