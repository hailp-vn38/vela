//! System settings: the deployment settings an Admin changes on the web instead of in the config
//! file (ADR 0173). Each section maps onto the [`AppConfig`] fields the runtime already reads.

use super::{AppConfig, ConfigError, EnrollmentTransport, McpResultDelivery, McpToolPolicy};
use browser::BrowserEndpointConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Section {
    Conversation,
    Speaker,
    DeviceEnrollment,
    DevicePush,
    Browser,
    History,
    Features,
}

impl Section {
    pub(crate) const ALL: [Self; 7] = [
        Self::Conversation,
        Self::Speaker,
        Self::DeviceEnrollment,
        Self::DevicePush,
        Self::Browser,
        Self::History,
        Self::Features,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Speaker => "speaker",
            Self::DeviceEnrollment => "device_enrollment",
            Self::DevicePush => "device_push",
            Self::Browser => "browser",
            Self::History => "history",
            Self::Features => "features",
        }
    }

    pub(crate) fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == key)
    }

    /// Whether a saved change reaches new sessions and requests without a restart.
    pub(crate) fn is_live(self) -> bool {
        matches!(
            self,
            Self::Conversation | Self::Speaker | Self::DeviceEnrollment
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SystemSettings {
    pub conversation: ConversationSettings,
    pub speaker: SpeakerSettings,
    pub device_enrollment: DeviceEnrollmentSettings,
    pub device_push: DevicePushSettings,
    pub browser: BrowserSettings,
    pub history: HistorySettings,
    pub features: FeatureSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConversationSettings {
    pub max_history_messages: usize,
    pub max_tool_result_chars: usize,
    pub max_calls_per_round: usize,
    pub max_rounds_per_turn: usize,
    pub tool_execution_budget_ms: u64,
    pub result_delivery: McpResultDelivery,
    pub tool_policy: Vec<McpToolPolicy>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpeakerSettings {
    pub similarity_threshold: f64,
    pub min_clip_ms: u64,
    pub max_clip_ms: u64,
    pub min_speech_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeviceEnrollmentSettings {
    pub enabled: bool,
    pub transport: EnrollmentTransport,
    pub code_ttl_seconds: u64,
}

/// The two passwords are not here: they are sealed separately and never returned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DevicePushSettings {
    pub enabled: bool,
    pub endpoint: String,
    pub broker_url: String,
    pub broker_username: String,
    pub client_username: String,
    pub web_endpoint: String,
    pub keepalive_seconds: u32,
    pub presence_interval_seconds: u32,
}

/// CDP endpoint of each browser role; empty turns the role off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserSettings {
    pub crawl: String,
    pub site_auth: String,
    pub news: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HistorySettings {
    pub enabled: bool,
    pub retention_days: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FeatureSettings {
    pub inference_api: bool,
    pub vision: bool,
    pub system_mcp: bool,
    pub memory: bool,
    pub wiki: bool,
    pub orchestrator: bool,
}

impl SystemSettings {
    pub(crate) fn from_config(config: &AppConfig) -> Self {
        let speaker = &config.speaker_recognition;
        let enrollment = &config.database.devices.enrollment;
        let push = &config.device_push;
        let endpoint = |role: &Option<BrowserEndpointConfig>| {
            role.as_ref()
                .map(|role| role.endpoint.clone())
                .unwrap_or_default()
        };
        Self {
            conversation: ConversationSettings {
                max_history_messages: config.llm.max_history_messages,
                max_tool_result_chars: config.llm.max_tool_result_chars,
                max_calls_per_round: config.llm.tools.max_calls_per_round,
                max_rounds_per_turn: config.llm.tools.max_rounds_per_turn,
                tool_execution_budget_ms: config.llm.tools.execution_budget_ms,
                result_delivery: config.mcp.result_delivery,
                tool_policy: config.mcp.tool_policy.clone(),
            },
            speaker: SpeakerSettings {
                similarity_threshold: speaker.similarity_threshold.into(),
                min_clip_ms: speaker.enrollment.min_clip_ms,
                max_clip_ms: speaker.enrollment.max_clip_ms,
                min_speech_ms: speaker.enrollment.min_speech_ms,
            },
            device_enrollment: DeviceEnrollmentSettings {
                enabled: enrollment.enabled,
                transport: enrollment.transport,
                code_ttl_seconds: enrollment.code_ttl_seconds,
            },
            device_push: DevicePushSettings {
                enabled: push.enabled,
                endpoint: push.endpoint.clone(),
                broker_url: push.broker_url.clone(),
                broker_username: push.broker_username.clone(),
                client_username: push.client_username.clone(),
                web_endpoint: push.web_endpoint.clone(),
                keepalive_seconds: push.keepalive_seconds,
                presence_interval_seconds: push.presence_interval_seconds,
            },
            browser: BrowserSettings {
                crawl: endpoint(&config.browser.crawl),
                site_auth: endpoint(&config.browser.site_auth),
                news: endpoint(&config.browser.news),
            },
            history: HistorySettings {
                enabled: config.database.history.enabled,
                retention_days: config.database.history.retention_days,
            },
            features: FeatureSettings {
                inference_api: config.api.inference_api_enabled,
                vision: config.vision.enabled,
                system_mcp: config.system_mcp.enabled,
                memory: config.memory.enabled,
                wiki: config.wiki.enabled,
                orchestrator: config.orchestrator.enabled,
            },
        }
    }

    pub(crate) fn section(&self, section: Section) -> Value {
        serde_json::to_value(self)
            .ok()
            .and_then(|all| all.get(section.key()).cloned())
            .unwrap_or_default()
    }

    /// Replaces `section` with `value`, which must name every field and nothing else.
    pub(crate) fn with_section(&self, section: Section, value: Value) -> Option<Self> {
        let mut all = serde_json::to_value(self).ok()?;
        all[section.key()] = value;
        serde_json::from_value(all).ok()
    }

    /// Like [`Self::with_section`] for a stored value: a field it lacks keeps its default, and one
    /// this version no longer has is ignored.
    pub(crate) fn with_stored_section(&self, section: Section, stored: &Value) -> Option<Self> {
        let mut value = self.section(section);
        for (name, field) in value.as_object_mut()? {
            if let Some(stored) = stored.get(name) {
                *field = stored.clone();
            }
        }
        self.with_section(section, value)
    }

    pub(crate) fn apply(&self, section: Section, config: &mut AppConfig) {
        match section {
            Section::Conversation => {
                let from = &self.conversation;
                config.llm.max_history_messages = from.max_history_messages;
                config.llm.max_tool_result_chars = from.max_tool_result_chars;
                config.llm.tools.max_calls_per_round = from.max_calls_per_round;
                config.llm.tools.max_rounds_per_turn = from.max_rounds_per_turn;
                config.llm.tools.execution_budget_ms = from.tool_execution_budget_ms;
                config.mcp.result_delivery = from.result_delivery;
                config.mcp.tool_policy = from.tool_policy.clone();
            }
            Section::Speaker => {
                let to = &mut config.speaker_recognition;
                to.similarity_threshold = self.speaker.similarity_threshold as f32;
                to.enrollment.min_clip_ms = self.speaker.min_clip_ms;
                to.enrollment.max_clip_ms = self.speaker.max_clip_ms;
                to.enrollment.min_speech_ms = self.speaker.min_speech_ms;
            }
            Section::DeviceEnrollment => {
                let to = &mut config.database.devices.enrollment;
                to.enabled = self.device_enrollment.enabled;
                to.transport = self.device_enrollment.transport;
                to.code_ttl_seconds = self.device_enrollment.code_ttl_seconds;
            }
            Section::DevicePush => {
                let (from, to) = (&self.device_push, &mut config.device_push);
                to.enabled = from.enabled;
                to.endpoint = from.endpoint.trim().to_owned();
                to.broker_url = from.broker_url.trim().to_owned();
                to.broker_username = from.broker_username.trim().to_owned();
                to.client_username = from.client_username.trim().to_owned();
                to.web_endpoint = from.web_endpoint.trim().to_owned();
                to.keepalive_seconds = from.keepalive_seconds;
                to.presence_interval_seconds = from.presence_interval_seconds;
            }
            Section::Browser => {
                let role = |endpoint: &str| {
                    let endpoint = endpoint.trim();
                    (!endpoint.is_empty()).then(|| BrowserEndpointConfig {
                        kind: "connect".into(),
                        endpoint: endpoint.to_owned(),
                    })
                };
                config.browser.crawl = role(&self.browser.crawl);
                config.browser.site_auth = role(&self.browser.site_auth);
                config.browser.news = role(&self.browser.news);
            }
            Section::History => {
                config.database.history.enabled = self.history.enabled;
                config.database.history.retention_days = self.history.retention_days;
            }
            Section::Features => {
                config.api.inference_api_enabled = self.features.inference_api;
                config.vision.enabled = self.features.vision;
                config.system_mcp.enabled = self.features.system_mcp;
                config.memory.enabled = self.features.memory;
                config.wiki.enabled = self.features.wiki;
                config.orchestrator.enabled = self.features.orchestrator;
            }
        }
    }

    /// `config` with `section` applied, or why the deployment cannot run with it.
    pub(crate) fn checked(
        &self,
        section: Section,
        config: &AppConfig,
    ) -> Result<AppConfig, ConfigError> {
        let mut config = config.clone();
        self.apply(section, &mut config);
        super::validation::validate_section(&config, section)?;
        Ok(config)
    }
}

#[cfg(test)]
#[path = "system_settings_tests.rs"]
mod tests;
