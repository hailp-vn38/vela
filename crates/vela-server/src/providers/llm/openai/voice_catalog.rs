use crate::providers::tts::voice_catalog::{
    VoiceCatalog, VoiceGender, build_catalog, match_canonical,
};

const FEMALE_VOICES: &[&str] = &["nova", "shimmer", "coral", "sage", "alloy"];
const MALE_VOICES: &[&str] = &["onyx", "echo", "ash", "ballad", "fable"];
const GUIDANCE: &str = "For a female voice on OpenAI Speech, choose 'nova', 'shimmer', 'coral', or 'sage'. For a male voice, choose 'onyx', 'echo', 'ash', 'ballad', or 'fable'.";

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
        "alloy",
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_voice,
    )
}
