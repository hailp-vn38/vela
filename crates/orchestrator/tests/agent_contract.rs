use orchestrator::{AgentDefinition, AgentMode};
#[test]
fn agent_instructions_are_supplied_as_text() {
    let agent = AgentDefinition::new("writer", "provider", "model")
        .with_instructions("write clearly")
        .with_mode(AgentMode::Primary);
    assert_eq!(agent.instructions, "write clearly");
}
