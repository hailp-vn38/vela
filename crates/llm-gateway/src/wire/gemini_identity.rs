//! Session and trajectory identity of an Antigravity request envelope.

use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use llm_types::ChatMessage;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Assistant text needed to tell one conversation of an account from another.
const CONVERSATION_KEY_CHARS: usize = 50;

pub(super) struct EnvelopeIdentity {
    pub request_id: String,
    pub labels: Value,
}

/// Session id in the client's `-<int64>` form. It stays the same for a conversation, which keeps
/// upstream prompt caching working, and changes when the process restarts.
pub(super) fn session_id(account_key: &str, messages: &[ChatMessage]) -> String {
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

    let digest = Sha256::digest(format!("{launch}:{account_key}:{conversation}"));
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    format!("-{}", u64::from_be_bytes(head) & (i64::MAX as u64))
}

/// `requestId` and `labels` describe the same trajectory and step, so they are built together.
pub(super) fn envelope_identity(
    session_id: &str,
    model: &str,
    content_count: usize,
) -> EnvelopeIdentity {
    let conversation = uuid_from_seed(&format!("antigravity:conversation:{session_id}"));
    let trajectory = uuid_from_seed(&format!(
        "antigravity:trajectory:{session_id}:{model}:agent"
    ));
    let step = (content_count * 2).saturating_sub(1).max(1);
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let used_claude = model.to_ascii_lowercase().contains("claude").to_string();
    EnvelopeIdentity {
        request_id: format!("agent/{conversation}/{now_ms}/{trajectory}/{step}"),
        labels: json!({
            "last_step_index": (step - 1).to_string(),
            "trajectory_id": trajectory.to_string(),
            "used_claude": used_claude,
            "used_claude_conservative": used_claude,
        }),
    }
}

fn uuid_from_seed(seed: &str) -> uuid::Uuid {
    let digest = Sha256::digest(seed);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes)
}

#[cfg(test)]
#[path = "gemini_identity_tests.rs"]
mod tests;
