//! The retired config shapes that startup refuses: an `llm` instance whose config carries a
//! `gateway_binding` names itself in the error.

use super::super::legacy_llm_instance_error;

#[test]
fn a_gateway_binding_on_an_openai_instance_names_the_instance() {
    let message = legacy_llm_instance_error(
        r#"
[providers.llm.instances.openai_bound]
adapter = "openai"
model = "gpt-4o-mini"
gateway_binding = "pool:github_copilot"
"#,
    )
    .expect("the gateway binding is refused");
    assert!(message.contains("openai_bound"), "{message}");
    assert!(message.contains("llm_gateway_models"), "{message}");
}
