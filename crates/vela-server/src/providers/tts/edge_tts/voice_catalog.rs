use crate::providers::tts::voice_catalog::{VoiceCatalog, VoiceGender, build_catalog};

const FEMALE_VOICES: &[&str] = &[
    "vi-VN-HoaiMyNeural",
    "en-US-AriaNeural",
    "en-US-JennyNeural",
];
const MALE_VOICES: &[&str] = &[
    "vi-VN-NamMinhNeural",
    "en-US-GuyNeural",
    "en-US-ChristopherNeural",
];
const GUIDANCE: &str = "For Vietnamese female narration choose 'vi-VN-HoaiMyNeural'; for Vietnamese male narration choose 'vi-VN-NamMinhNeural'.";

pub(crate) fn match_edge_voice(candidate: &str) -> Option<(String, VoiceGender)> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    let voice = super::voices::VOICES
        .iter()
        .find(|voice| voice.id.eq_ignore_ascii_case(trimmed))?;
    let gender = if voice.name.contains("(Female") {
        VoiceGender::Female
    } else {
        VoiceGender::Male
    };
    Some((voice.id.to_owned(), gender))
}

pub(crate) fn catalog(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    build_catalog(
        "vi-VN-HoaiMyNeural",
        FEMALE_VOICES,
        MALE_VOICES,
        GUIDANCE,
        model_or_voice_spec,
        runtime_default_voice,
        match_edge_voice,
    )
}
