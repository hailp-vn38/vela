use crate::providers::{
    chillaudio_task::voices,
    tts::voice_catalog::{VoiceCatalog, VoiceGender, build_catalog},
};

const FEMALE_VOICES: &[&str] = &[
    "BV421_vivn_streaming",
    "vi_female_huong",
    "BV074_streaming",
    "BV562_streaming",
];
const MALE_VOICES: &[&str] = &[
    "BV075_streaming",
    "BV560_streaming",
    "multi_male_felipe_uranus_bigtts",
];
const GUIDANCE: &str = "For a Vietnamese female voice on ChillAudio Task, choose 'BV421_vivn_streaming', 'vi_female_huong', 'BV074_streaming', or 'BV562_streaming'. For a Vietnamese male voice, choose 'BV075_streaming', 'BV560_streaming', or 'multi_male_felipe_uranus_bigtts'.";

/// Accepts any catalog voice. The catalog carries no gender, so voices outside the curated
/// lists are inferred from a `male` marker in their ID and otherwise treated as female.
pub(crate) fn match_voice(candidate: &str) -> Option<(String, VoiceGender)> {
    let voice = voices::TASK_VOICES
        .iter()
        .find(|voice| voice.id.eq_ignore_ascii_case(candidate.trim()))?;
    let id = voice.id.to_ascii_lowercase();
    let male = MALE_VOICES.contains(&voice.id)
        || (!FEMALE_VOICES.contains(&voice.id) && id.contains("male") && !id.contains("female"));
    let gender = if male {
        VoiceGender::Male
    } else {
        VoiceGender::Female
    };
    Some((voice.id.to_owned(), gender))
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
