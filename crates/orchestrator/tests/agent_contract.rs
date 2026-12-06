use orchestrator::{AgentDefinition, AgentMode};
#[test]
fn agent_instructions_are_supplied_as_text() {
    let agent = AgentDefinition::new("writer", "provider", "model")
        .with_instructions("write clearly")
        .with_mode(AgentMode::Primary);
    assert_eq!(agent.instructions, "write clearly");
}

use orchestrator::{ConfigReason, ErrorCode};
#[test]
fn error_codes_are_stable() {
    assert_eq!(ErrorCode::InvalidInput.as_str(), "INVALID_INPUT");
    assert_eq!(ErrorCode::StoreAlreadyOwned.as_str(), "STORE_ALREADY_OWNED");
    assert_eq!(ConfigReason::DuplicateTool.as_str(), "DUPLICATE_TOOL");
}
