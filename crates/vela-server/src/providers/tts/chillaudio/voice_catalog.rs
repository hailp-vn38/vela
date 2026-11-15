use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical,
};

const FEMALE_VOICES: &[&str] = &["BV421_vivn_streaming", "vi_female_huong", "BV074_streaming"];
const MALE_VOICES: &[&str] = &["BV075_streaming"];
const GUIDANCE: &str = "For a female voice on ChillAudio, choose 'BV421_vivn_streaming', 'vi_female_huong', or 'BV074_streaming'. For a male voice, choose 'BV075_streaming'.";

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
        "BV421_vivn_streaming",
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_voice,
    )
}
