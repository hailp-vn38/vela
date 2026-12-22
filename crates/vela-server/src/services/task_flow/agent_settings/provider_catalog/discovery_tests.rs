use super::*;

fn entry(provider_ref: &str, tags: &[&str]) -> ResolvedLlmProvider {
    ResolvedLlmProvider {
        provider_ref: provider_ref.to_owned(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        ..unconfigured_provider(&OrchestratorSectionConfig::default())
    }
}

fn refs(catalog: &[ResolvedLlmProvider]) -> Vec<&str> {
    catalog.iter().map(|p| p.provider_ref.as_str()).collect()
}

#[test]
fn the_server_default_leads_the_catalog() {
    let mut catalog = vec![entry("a", &["chat"]), entry("b", &["chat"])];

    put_default_first(&mut catalog, "b", &OrchestratorSectionConfig::default());

    assert_eq!(refs(&catalog), ["b", "a"]);
}

#[test]
fn without_a_default_that_can_chat_the_catalog_starts_unconfigured() {
    for default_ref in ["", "deleted", "vision_only"] {
        let mut catalog = vec![entry("a", &["chat"]), entry("vision_only", &["vision"])];

        put_default_first(
            &mut catalog,
            default_ref,
            &OrchestratorSectionConfig::default(),
        );

        assert!(!catalog[0].is_configured(), "default {default_ref:?}");
        assert_eq!(refs(&catalog)[1..], ["a", "vision_only"]);
    }
}
