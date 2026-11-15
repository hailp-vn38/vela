use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical,
};

const FEMALE_VOICES: &[&str] = &[
    "ngoc_huyen",
    "diem_trinh",
    "mai_linh",
    "mai_loan",
    "my_yen",
    "thuc_trinh",
];
const MALE_VOICES: &[&str] = &[
    "manh_dung",
    "duc_an",
    "duc_duy",
    "hung_thinh",
    "phat_tai",
    "thanh_dat",
    "tuan_ngoc",
    "storyvert",
];
const GUIDANCE: &str = "For a female voice on Kokoro Vietnamese, choose 'ngoc_huyen' or 'diem_trinh'. For a male voice, choose 'manh_dung' or 'duc_an'.";

pub(crate) fn match_voice(candidate: &str) -> Option<(String, VoiceGender)> {
    if let Some(voice) = match_canonical(candidate, FEMALE_VOICES) {
        return Some((voice.to_owned(), VoiceGender::Female));
    }
    match_canonical(candidate, MALE_VOICES).map(|voice| (voice.to_owned(), VoiceGender::Male))
}

pub(crate) fn catalog(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    build_catalog(
        "diem_trinh",
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_voice,
    )
}
