use serde_json::{Value, json};

use super::{IDENTITY, is_prompt_refusal, move_system_to_contents, system_instruction};

fn texts(instruction: &Value) -> Vec<&str> {
    instruction["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|part| part["text"].as_str().expect("text"))
        .collect()
}

#[test]
fn identity_leads_and_the_callers_prompt_is_kept() {
    let instruction = system_instruction(["Bạn là Vela.", "  "].into_iter());
    assert_eq!(instruction["role"], "user");
    assert_eq!(texts(&instruction), [IDENTITY, "Bạn là Vela."]);

    let own = "You are Antigravity, a helper.";
    assert_eq!(texts(&system_instruction([own].into_iter())), [own]);
    assert_eq!(texts(&system_instruction(std::iter::empty())), [IDENTITY]);
}

#[test]
fn text_of_other_agents_is_rewritten() {
    for (from, to) in [
        (
            "x-anthropic-billing-header: cc_version=2.1;\n\nKeep.",
            "Keep.",
        ),
        (
            "You are Claude Code, Anthropic's official CLI for Claude.\nKeep.",
            "Keep.",
        ),
        (
            "  You are Codex, a coding agent based on GPT-5.\nKeep.",
            "Keep.",
        ),
        ("You are ZCode.\nKeep.", "Keep."),
        (
            "You are Hermes Agent, built by Nous Research. Be direct: yes\nKeep.",
            "You are an AI assistant.\nKeep.",
        ),
        (
            "You are a personal assistant running inside OpenClaw.",
            "You are a personal assistant running inside Antigravity.",
        ),
        (
            "OpenCode OPENCODE opencode",
            "Antigravity ANTIGRAVITY antigravity",
        ),
    ] {
        assert_eq!(texts(&system_instruction([from].into_iter()))[1], to);
    }
    let emptied = system_instruction(["You are ZCode."].into_iter());
    assert_eq!(texts(&emptied), [IDENTITY]);
}

#[test]
fn security_rules_of_the_caller_are_kept() {
    let rule = "IMPORTANT: Assist with authorized security testing only.";
    assert_eq!(texts(&system_instruction([rule].into_iter()))[1], rule);
}

#[test]
fn only_a_429_without_details_is_a_prompt_refusal() {
    let body = |details: Value| {
        json!({"error": {
            "code": 429,
            "message": "Resource has been exhausted (e.g. check quota).",
            "status": "RESOURCE_EXHAUSTED",
            "details": details,
        }})
        .to_string()
    };
    assert!(is_prompt_refusal(429, &body(json!([]))));
    assert!(!is_prompt_refusal(503, &body(json!([]))));
    assert!(!is_prompt_refusal(
        429,
        &body(json!([{"retryDelay": "3s"}]))
    ));
    assert!(!is_prompt_refusal(429, ""));
}

#[test]
fn moved_system_text_leads_the_first_user_turn() {
    let envelope = json!({"request": {
        "systemInstruction": system_instruction(["rules"].into_iter()),
        "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
    }});
    let moved = move_system_to_contents(&envelope).expect("moved");
    assert_eq!(texts(&moved["request"]["systemInstruction"]), [IDENTITY]);
    assert_eq!(
        moved["request"]["contents"],
        json!([{"role": "user", "parts": [{"text": "rules"}, {"text": "hi"}]}])
    );
    assert_eq!(move_system_to_contents(&moved), None);
}
