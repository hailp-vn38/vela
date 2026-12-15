//! LLM capability tag vocabulary shared by configuration, the LLM gateway and providers,
//! plus the request, event, output and error types that the LLM wire uses.

mod error;
mod event;
mod media;
mod output;
mod request;
pub mod responses_input;

pub use error::LlmError;
pub use event::{LlmEvent, LlmEventStream, TokenUsage};
pub use media::{LlmDiagnosticMedia, MediaPart, ReferenceImage};
pub use output::{LlmOutput, collect_chat_stream};
pub use request::{
    ChatMessage, GenerationOverrides, LlmRequest, REASONING_EFFORTS, ToolCall, ToolDefinition,
    UsageSource, effective_generation,
};

pub const LLM_CAPABILITY_TAGS: &[&str] = &[
    "chat",
    "vision",
    "image",
    "video",
    "audio",
    "reasoning",
    "embedding",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmCapabilityTag {
    Chat,
    Vision,
    Image,
    Video,
    Audio,
    Reasoning,
    Embedding,
}

impl LlmCapabilityTag {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Vision => "vision",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Reasoning => "reasoning",
            Self::Embedding => "embedding",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "chat" => Some(Self::Chat),
            "vision" => Some(Self::Vision),
            "image" => Some(Self::Image),
            "video" => Some(Self::Video),
            "audio" | "tts" | "TTS" => Some(Self::Audio),
            "reasoning" => Some(Self::Reasoning),
            "embedding" => Some(Self::Embedding),
            _ => None,
        }
    }
}

pub fn effective_capability_tags(tags: Option<&[String]>) -> Vec<LlmCapabilityTag> {
    let parsed: Vec<LlmCapabilityTag> = tags
        .unwrap_or(&[])
        .iter()
        .filter_map(|tag| LlmCapabilityTag::parse(tag))
        .collect();
    if parsed.is_empty() {
        vec![LlmCapabilityTag::Chat]
    } else {
        parsed
    }
}

pub fn capability_tags_support(tags: &[LlmCapabilityTag], tag: LlmCapabilityTag) -> bool {
    tags.contains(&tag)
        || (tag == LlmCapabilityTag::Chat && tags.contains(&LlmCapabilityTag::Reasoning))
}

pub fn valid_llm_tags(tags: Option<&[String]>) -> bool {
    let Some(tags) = tags else {
        return true;
    };
    if tags.is_empty() || tags.len() > LLM_CAPABILITY_TAGS.len() {
        return false;
    }
    for (idx, tag) in tags.iter().enumerate() {
        let Some(parsed) = LlmCapabilityTag::parse(tag) else {
            return false;
        };
        if tags[..idx]
            .iter()
            .any(|earlier| earlier == tag || LlmCapabilityTag::parse(earlier) == Some(parsed))
        {
            return false;
        }
    }
    true
}

pub fn effective_llm_tags(tags: Option<&[String]>) -> Vec<String> {
    match tags {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ => vec!["chat".to_owned()],
    }
}
