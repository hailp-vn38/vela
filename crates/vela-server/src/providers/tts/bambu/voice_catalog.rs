use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical,
};

use super::assets::DEFAULT_VOICE;

const FEMALE_VOICES: &[&str] = &["vi_nu2_bac", "vi_nu1_bac", "vi_nu4_bac", "vi_nu6_nam"];
const MALE_VOICES: &[&str] = &[
    "vi_nam1_bac",
    "vi_nam2_bac",
    "vi_nam4_bac",
    "vi_nam10_bac",
    "vi_nam7_nam",
    "vi_nam8_nam",
];
const GUIDANCE: &str = "For a female voice on Bambu Breeze, choose 'vi_nu2_bac' (Northern) or 'vi_nu6_nam' (Southern). For a male voice, choose 'vi_nam1_bac' (Northern) or 'vi_nam7_nam' (Southern).";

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
        DEFAULT_VOICE,
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_voice,
    )
}
