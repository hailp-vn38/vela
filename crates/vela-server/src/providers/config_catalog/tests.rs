use super::*;
#[test]
fn references_preserve_source_and_reject_malformed_or_wrong_kind() {
    let db = ProviderRef::parse("primary", Some("llm")).unwrap();
    let config = ProviderRef::parse("config:llm:primary", Some("llm")).unwrap();
    assert_ne!(db, config);
    assert_eq!(config.key, "primary");
    assert_eq!(config.public_key(), "config:llm:primary");
    assert_eq!(db.public_key(), "primary");
    for key in [
        "config:tts:primary",
        "config:llm:",
        "config:llm:a:b",
        "config:vision:a",
        "config:llm:../a",
        "config:llm:a b",
        "config:llm",
    ] {
        assert!(ProviderRef::parse(key, Some("llm")).is_err(), "{key}");
    }
}

#[test]
fn gateway_refs_canonicalize_the_model_ref() {
    let long = ProviderRef::parse("gateway:openai_codex/gpt-6-luna", Some("llm")).unwrap();
    let short = ProviderRef::parse("gateway:cx/gpt-6-luna", None).unwrap();
    assert_eq!(long, short);
    assert_eq!(short.origin, ProviderOrigin::Gateway);
    assert_eq!(short.kind, "llm");
    assert_eq!(short.public_key(), "gateway:cx/gpt-6-luna");
    let pinned = ProviderRef::parse("gateway:cx/gpt-6-luna@acct_one", Some("llm")).unwrap();
    assert_eq!(pinned.public_key(), "gateway:cx/gpt-6-luna@acct_one");
}

#[test]
fn gateway_refs_reject_malformed_model_refs_and_other_kinds() {
    for key in [
        "gateway:",
        "gateway:cx",
        "gateway:xx/model",
        "gateway:cx/",
        "gateway:cx/has space",
        "gateway:cx/model@",
    ] {
        assert!(ProviderRef::parse(key, Some("llm")).is_err(), "{key}");
    }
    assert!(ProviderRef::parse("gateway:cx/model", Some("tts")).is_err());
}
