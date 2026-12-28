use llm_types::ChatMessage;

use super::{envelope_identity, session_id, uuid_from_seed};

fn conversation(answer: &str) -> Vec<ChatMessage> {
    vec![
        ChatMessage::User {
            content: "hi".to_owned(),
        },
        ChatMessage::AssistantText {
            content: answer.to_owned(),
        },
    ]
}

#[test]
fn session_id_is_numeric_and_stable_per_conversation() {
    let first = conversation(&"a".repeat(60));
    let mut later = first.clone();
    later.push(ChatMessage::User {
        content: "next".to_owned(),
    });

    let id = session_id("acc", &first);
    assert!(
        id.strip_prefix('-')
            .is_some_and(|n| n.parse::<i64>().is_ok())
    );
    assert_eq!(id, session_id("acc", &later));
    assert_ne!(id, session_id("acc", &conversation(&"b".repeat(60))));
    assert_ne!(id, session_id("other", &first));
}

#[test]
fn short_conversations_share_the_account_session() {
    assert_eq!(
        session_id("acc", &[]),
        session_id("acc", &conversation("short"))
    );
}

#[test]
fn request_id_and_labels_describe_the_same_step() {
    let identity = envelope_identity("-42", "claude-sonnet-4-6", 3);
    let parts: Vec<&str> = identity.request_id.split('/').collect();

    assert_eq!(parts.len(), 5);
    assert_eq!(parts[0], "agent");
    assert_eq!(parts[4], "5");
    assert_eq!(identity.labels["trajectory_id"], parts[3]);
    assert_eq!(identity.labels["last_step_index"], "4");
    assert_eq!(identity.labels["used_claude"], "true");
    assert_eq!(identity.labels["used_claude_conservative"], "true");
}

#[test]
fn seeded_uuid_matches_9router() {
    assert_eq!(
        uuid_from_seed("antigravity:conversation:-42").to_string(),
        "926f0165-fc30-5f09-8ac5-b5377d48f9e1"
    );
}
