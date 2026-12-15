use llm_types::{
    LlmCapabilityTag, capability_tags_support, effective_capability_tags, effective_llm_tags,
    valid_llm_tags,
};

#[test]
fn parse_accepts_tts_aliases_as_audio() {
    assert_eq!(
        LlmCapabilityTag::parse(" tts "),
        Some(LlmCapabilityTag::Audio)
    );
    assert_eq!(
        LlmCapabilityTag::parse("TTS"),
        Some(LlmCapabilityTag::Audio)
    );
    assert_eq!(LlmCapabilityTag::parse("unknown"), None);
}

#[test]
fn missing_or_unknown_tags_default_to_chat() {
    assert_eq!(
        effective_capability_tags(None),
        vec![LlmCapabilityTag::Chat]
    );
    let unknown = vec!["nope".to_owned()];
    assert_eq!(
        effective_capability_tags(Some(&unknown)),
        vec![LlmCapabilityTag::Chat]
    );
    assert_eq!(effective_llm_tags(Some(&[])), vec!["chat".to_owned()]);
}

#[test]
fn reasoning_implies_chat() {
    assert!(capability_tags_support(
        &[LlmCapabilityTag::Reasoning],
        LlmCapabilityTag::Chat
    ));
    assert!(!capability_tags_support(
        &[LlmCapabilityTag::Chat],
        LlmCapabilityTag::Vision
    ));
}

#[test]
fn valid_llm_tags_rejects_empty_unknown_and_alias_duplicates() {
    assert!(valid_llm_tags(None));
    assert!(!valid_llm_tags(Some(&[])));
    assert!(!valid_llm_tags(Some(&[
        "chat".to_owned(),
        "bogus".to_owned()
    ])));
    assert!(!valid_llm_tags(Some(&[
        "audio".to_owned(),
        "tts".to_owned()
    ])));
    assert!(valid_llm_tags(Some(&[
        "chat".to_owned(),
        "vision".to_owned()
    ])));
}
