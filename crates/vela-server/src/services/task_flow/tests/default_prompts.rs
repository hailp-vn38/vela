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

/// The routing block that was appended to the `daily_root` default before cloud_worker was removed.
const RETIRED_ROUTING_GUIDANCE: &str = "## Long-running task routing\nDo not delegate long research or report tasks to Voice-sourced Tasks, which have a five-minute Job Budget. Delegate those tasks to `cloud_worker` only for Chat/API Tasks.";

#[test]
fn daily_root_with_the_retired_routing_block_is_an_old_default() {
    let stored = format!(
        "{}\n\n{RETIRED_ROUTING_GUIDANCE}",
        default_prompt("daily_root").unwrap()
    );
    assert!(is_old_default_prompt("daily_root", &stored));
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
