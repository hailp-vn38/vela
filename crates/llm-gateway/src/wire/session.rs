//! Identity of a conversation as the upstream sees it. Vendors format the same digest their own way.

use std::sync::OnceLock;

use llm_types::ChatMessage;
use sha2::{Digest, Sha256};

/// Assistant text needed to tell one conversation of an account from another.
const CONVERSATION_KEY_CHARS: usize = 50;

/// Digest that stays the same for a conversation, which keeps upstream prompt caching working, and
/// changes when the process restarts.
pub(super) fn conversation_digest(account_key: &str, messages: &[ChatMessage]) -> [u8; 32] {
    static LAUNCH_ID: OnceLock<uuid::Uuid> = OnceLock::new();
    let launch = LAUNCH_ID.get_or_init(uuid::Uuid::new_v4);

    let conversation: String = messages
        .iter()
        .filter_map(|message| match message {
            ChatMessage::AssistantText { content } => Some(content.as_str()),
            _ => None,
        })
        .flat_map(str::chars)
        .take(CONVERSATION_KEY_CHARS)
        .collect();
    let conversation = if conversation.chars().count() < CONVERSATION_KEY_CHARS {
        ""
    } else {
        &conversation
    };
    Sha256::digest(format!("{launch}:{account_key}:{conversation}")).into()
}
