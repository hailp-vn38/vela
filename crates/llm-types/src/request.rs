use serde_json::Value;

/// Call-site category used to attribute token telemetry without retaining request content.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    Voice,
    Job,
    WikiChat,
    Memory,
    Diagnostic,
    InferenceApi,
    #[default]
    Other,
}

impl UsageSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::Job => "job",
            Self::WikiChat => "wiki_chat",
            Self::Memory => "memory",
            Self::Diagnostic => "diagnostic",
            Self::InferenceApi => "inference_api",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "voice" => Some(Self::Voice),
            "job" => Some(Self::Job),
            "wiki_chat" => Some(Self::WikiChat),
            "memory" => Some(Self::Memory),
            "diagnostic" => Some(Self::Diagnostic),
            "inference_api" => Some(Self::InferenceApi),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ChatMessage {
    System {
        content: String,
    },
    User {
        content: String,
    },
    AssistantText {
        content: String,
    },
    AssistantToolCalls {
        calls: Vec<ToolCall>,
    },
    ToolResult {
        tool_call_id: String,
        content: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GenerationOverrides {
    pub max_tokens: Option<u32>,
    pub temperature_percent: Option<u16>,
    pub reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LlmRequest {
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    /// Per-request overrides merged into the Pool Model config once, inside the provider.
    pub generation: Option<GenerationOverrides>,
    /// Source attribution for metadata-only usage telemetry.
    pub usage_source: UsageSource,
}

impl LlmRequest {
    pub fn text_turn(text: String) -> Self {
        Self {
            messages: vec![ChatMessage::User { content: text }],
            tools: Vec::new(),
            generation: None,
            usage_source: UsageSource::Other,
        }
    }

    pub fn with_usage_source(mut self, source: UsageSource) -> Self {
        self.usage_source = source;
        self
    }
}

impl From<String> for LlmRequest {
    fn from(value: String) -> Self {
        Self::text_turn(value)
    }
}

impl From<&str> for LlmRequest {
    fn from(value: &str) -> Self {
        Self::text_turn(value.to_owned())
    }
}
