use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical,
};

const FEMALE_VOICES: &[&str] = &["ngoc_huyen"];
const MALE_VOICES: &[&str] = &[];
const GUIDANCE: &str = "ViFastTTS supports a single Vietnamese female voice: 'ngoc_huyen'.";

pub(crate) fn match_voice(candidate: &str) -> Option<(String, VoiceGender)> {
    match_canonical(candidate, FEMALE_VOICES).map(|voice| (voice.to_owned(), VoiceGender::Female))
}

pub(crate) fn catalog(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    build_catalog(
        "ngoc_huyen",
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_voice,
    )
}
