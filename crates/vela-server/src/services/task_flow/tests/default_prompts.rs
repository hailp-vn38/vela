use super::super::agent_settings::{
    AgentConfigOverride, PersistedBackgroundSettings, is_old_default_prompt,
    load_persisted_settings, save_persisted_settings,
};
use super::super::{AGENT_SPECS, default_prompts::default_prompt};

#[test]
fn default_prompt_matches_previous_constant() {
    for agent_id in AGENT_SPECS.iter().map(|spec| spec.id) {
        let prompt = default_prompt(agent_id).expect("default prompt");
        assert!(
            is_old_default_prompt(agent_id, prompt),
            "the hash of prompts/{agent_id}.md is not in OLD_DEFAULT_PROMPTS"
        );
    }
}

#[test]
fn unknown_agent_has_no_default_prompt() {
    assert_eq!(default_prompt("no_such_agent"), None);
}

#[test]
fn saved_copy_of_the_current_default_prompt_follows_the_new_default() {
    let store = std::env::temp_dir().join(format!("default-prompt-{}", uuid::Uuid::new_v4()));
    let mut settings = PersistedBackgroundSettings::default();
    for agent_id in AGENT_SPECS.iter().map(|spec| spec.id) {
        settings.agents.insert(
            agent_id.into(),
            AgentConfigOverride {
                steps: Some(9),
                system_prompt: Some(default_prompt(agent_id).unwrap().into()),
                ..Default::default()
            },
        );
    }
    save_persisted_settings(&store, &settings).unwrap();
    let loaded = load_persisted_settings(&store).unwrap();
    for agent_id in AGENT_SPECS.iter().map(|spec| spec.id) {
        assert_eq!(loaded.agents[agent_id].system_prompt, None, "{agent_id}");
        assert_eq!(loaded.agents[agent_id].steps, Some(9), "{agent_id}");
    }
    std::fs::remove_dir_all(store).unwrap();
}
