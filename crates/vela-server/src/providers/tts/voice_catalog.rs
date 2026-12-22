//! Shared voice intent parsing and resolution across compiled TTS adapters.

use super::TtsAdapterRules;
use crate::providers::compiled_provider_adapter_registry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGender {
    Female,
    Male,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceCatalog {
    pub default_voice: String,
    pub female_voices: Vec<String>,
    pub male_voices: Vec<String>,
    pub guidance: String,
}

/// Kept as an alias for callers that used the earlier public name.
pub type AdapterVoiceCatalog = VoiceCatalog;

/// Recognizes semantic gender requests such as `female`, `vi-female`, `nữ`, and `giọng nam`.
pub fn parse_gender_intent(raw: &str) -> Option<VoiceGender> {
    let normalized = raw.trim().to_lowercase();
    match normalized.as_str() {
        "female" | "vi-female" | "vi_female" | "nu" | "nữ" | "giong_nu" | "giong-nu"
        | "giọng nữ" | "woman" | "girl" => Some(VoiceGender::Female),
        "male" | "vi-male" | "vi_male" | "nam" | "giong_nam" | "giong-nam" | "giọng nam"
        | "man" | "boy" => Some(VoiceGender::Male),
        _ => None,
    }
}

pub(crate) fn normalize_voice_token(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace('-', "_")
}

pub(crate) fn match_canonical<'a>(candidate: &str, list: &[&'a str]) -> Option<&'a str> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(&exact) = list
        .iter()
        .find(|&&voice| voice.eq_ignore_ascii_case(trimmed))
    {
        return Some(exact);
    }
    let normalized = normalize_voice_token(trimmed);
    list.iter()
        .copied()
        .find(|voice| normalize_voice_token(voice) == normalized)
}

pub(crate) fn split_model_and_voice_spec(spec: Option<&str>) -> (Option<&str>, Option<&str>) {
    let Some(raw) = spec.map(str::trim).filter(|spec| !spec.is_empty()) else {
        return (None, None);
    };
    if let Some((left, right)) = raw.split_once(':') {
        let model = left.trim();
        let voice = right.trim();
        (
            (!model.is_empty()).then_some(model),
            (!voice.is_empty()).then_some(voice),
        )
    } else {
        (Some(raw), Some(raw))
    }
}

/// Splits TTS `{model}:{voice}` identifiers while preserving OpenAI LLM ids such as `model:free`.
pub(crate) fn split_adapter_model_and_voice<'a>(
    adapter: &str,
    raw_model: &'a str,
) -> (&'a str, Option<&'a str>) {
    let trimmed = raw_model.trim();
    let Some((left, right)) = trimmed.split_once(':') else {
        return (trimmed, None);
    };
    let model = left.trim();
    let voice = right.trim();
    if model.is_empty() || voice.is_empty() {
        return (trimmed, None);
    }
    if adapter.eq_ignore_ascii_case("openai") {
        let model_lower = model.to_ascii_lowercase();
        let is_tts_model = model_lower.starts_with("tts-") || model_lower.contains("tts");
        let is_openai_voice =
            crate::providers::llm::openai::voice_catalog::match_voice(voice).is_some();
        if !is_tts_model && !is_openai_voice {
            return (trimmed, None);
        }
    }
    (model, Some(voice))
}

/// Builds the common catalog shape while letting an adapter own voice matching and fallback data.
pub(crate) fn build_catalog(
    fallback_default: &str,
    female_voices: &[&str],
    male_voices: &[&str],
    guidance: &str,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
    mut match_voice: impl FnMut(&str) -> Option<(String, VoiceGender)>,
) -> VoiceCatalog {
    let (_, spec_voice) = split_model_and_voice_spec(model_or_voice_spec);
    let resolved_default = runtime_default_voice
        .and_then(|voice| match_voice(voice).map(|(id, _)| id))
        .or_else(|| spec_voice.and_then(|voice| match_voice(voice).map(|(id, _)| id)))
        .unwrap_or_else(|| fallback_default.to_owned());

    VoiceCatalog {
        default_voice: resolved_default,
        female_voices: female_voices
            .iter()
            .map(|voice| (*voice).to_owned())
            .collect(),
        male_voices: male_voices
            .iter()
            .map(|voice| (*voice).to_owned())
            .collect(),
        guidance: guidance.to_owned(),
    }
}

pub(crate) fn fallback_voice_catalog(
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    crate::providers::llm::openai::voice_catalog::catalog(
        model_or_voice_spec,
        runtime_default_voice,
    )
}

pub(crate) fn fallback_match_voice(candidate: &str) -> Option<(String, VoiceGender)> {
    crate::providers::llm::openai::voice_catalog::match_voice(candidate)
}

pub fn catalog_for_adapter(
    adapter: &str,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
) -> VoiceCatalog {
    compiled_provider_adapter_registry()
        .tts(adapter)
        .map(|rules| rules.voice_catalog(model_or_voice_spec, runtime_default_voice))
        .unwrap_or_else(|| fallback_voice_catalog(model_or_voice_spec, runtime_default_voice))
}

fn match_voice(
    rules: Option<&'static dyn TtsAdapterRules>,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
    candidate: &str,
) -> Option<(String, VoiceGender)> {
    match rules {
        Some(rules) => rules.match_voice(model_or_voice_spec, runtime_default_voice, candidate),
        None => fallback_match_voice(candidate),
    }
}

/// Resolves a requested voice or gender intent to a canonical voice for the selected adapter.
pub fn resolve_tts_voice(
    adapter: &str,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
    requested_voice: Option<&str>,
) -> String {
    let rules = compiled_provider_adapter_registry().tts(adapter);
    let catalog = rules
        .map(|rules| rules.voice_catalog(model_or_voice_spec, runtime_default_voice))
        .unwrap_or_else(|| fallback_voice_catalog(model_or_voice_spec, runtime_default_voice));

    let Some(raw) = requested_voice
        .map(str::trim)
        .filter(|voice| !voice.is_empty())
    else {
        return catalog.default_voice;
    };

    if raw.eq_ignore_ascii_case("default")
        || raw.eq_ignore_ascii_case("vi-default")
        || raw.eq_ignore_ascii_case("vi_default")
        || (raw.eq_ignore_ascii_case("alloy") && rules.is_some())
    {
        return catalog.default_voice;
    }

    if let Some((canonical_id, _)) =
        match_voice(rules, model_or_voice_spec, runtime_default_voice, raw)
    {
        return canonical_id;
    }

    let target_gender =
        parse_gender_intent(raw).or_else(|| rules.and_then(|rules| rules.family_gender(raw)));
    if let Some(gender) = target_gender {
        return voice_of_gender(
            rules,
            model_or_voice_spec,
            runtime_default_voice,
            &catalog,
            gender,
        )
        .unwrap_or(catalog.default_voice);
    }

    catalog.default_voice
}

/// The default voice when it has this gender, else the first catalog voice that does.
fn voice_of_gender(
    rules: Option<&'static dyn TtsAdapterRules>,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
    catalog: &VoiceCatalog,
    gender: VoiceGender,
) -> Option<String> {
    let default_gender = match_voice(
        rules,
        model_or_voice_spec,
        runtime_default_voice,
        &catalog.default_voice,
    )
    .map(|(_, gender)| gender);
    if default_gender == Some(gender) {
        return Some(catalog.default_voice.clone());
    }
    match gender {
        VoiceGender::Female => catalog.female_voices.first().cloned(),
        VoiceGender::Male => catalog.male_voices.first().cloned(),
    }
}

/// Like `resolve_tts_voice` for a voice the caller named, but `None` when the adapter has no such
/// voice or gender instead of the default voice.
pub(crate) fn match_requested_voice(
    adapter: &str,
    model_or_voice_spec: Option<&str>,
    runtime_default_voice: Option<&str>,
    requested_voice: &str,
) -> Option<String> {
    let rules = compiled_provider_adapter_registry().tts(adapter);
    if let Some((voice, _)) = match_voice(
        rules,
        model_or_voice_spec,
        runtime_default_voice,
        requested_voice,
    ) {
        return Some(voice);
    }
    let gender = parse_gender_intent(requested_voice)?;
    let catalog = catalog_for_adapter(adapter, model_or_voice_spec, runtime_default_voice);
    voice_of_gender(
        rules,
        model_or_voice_spec,
        runtime_default_voice,
        &catalog,
        gender,
    )
}
