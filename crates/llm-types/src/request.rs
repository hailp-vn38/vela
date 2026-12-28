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
    /// Opaque token some models attach to a call and require back, unchanged, with its result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GenerationOverrides {
    pub max_tokens: Option<u32>,
    pub temperature_percent: Option<u16>,
    pub reasoning_effort: Option<String>,
}

pub const REASONING_EFFORTS: &[&str] = &["low", "medium", "high"];

/// Merges per-request overrides into the Pool Model generation config. Max tokens are capped
/// by the pool's `max_tokens` and `context_limit_tokens`; temperature is capped at 200;
/// unknown reasoning efforts are ignored.
pub fn effective_generation(
    pool: GenerationOverrides,
    context_limit_tokens: Option<u32>,
    overrides: Option<&GenerationOverrides>,
) -> GenerationOverrides {
    let Some(overrides) = overrides else {
        return pool;
    };
    let max_tokens = overrides.max_tokens.map_or(pool.max_tokens, |requested| {
        let capped = pool.max_tokens.map_or(requested, |cfg| requested.min(cfg));
        let capped = context_limit_tokens.map_or(capped, |limit| capped.min(limit));
        Some(capped.max(1))
    });
    let temperature_percent = overrides
        .temperature_percent
        .map(|pct| pct.min(200))
        .or(pool.temperature_percent);
    let reasoning_effort = overrides
        .reasoning_effort
        .clone()
        .filter(|effort| REASONING_EFFORTS.contains(&effort.as_str()))
        .or(pool.reasoning_effort);
    GenerationOverrides {
        max_tokens,
        temperature_percent,
        reasoning_effort,
    }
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
