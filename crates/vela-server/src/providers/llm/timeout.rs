//! Timeout profiles and the limits an LLM call may set. The `openai` adapter and the `gateway:`
//! providers share them.

use std::time::Duration;

use orchestrator::RequestLimits;
use serde::{Deserialize, Serialize};

pub const TIMEOUT_PROFILES: &[&str] = &["interactive", "standard", "agentic", "custom"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeoutProfile {
    Interactive,
    Standard,
    Agentic,
    Custom,
}

impl TimeoutProfile {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "interactive" => Some(Self::Interactive),
            "standard" => Some(Self::Standard),
            "agentic" => Some(Self::Agentic),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Standard => "standard",
            Self::Agentic => "agentic",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CustomLimits {
    pub first_byte_ms: Option<u64>,
    pub idle_ms: Option<u64>,
    pub max_total_ms: Option<u64>,
}

pub fn resolve(
    profile: Option<TimeoutProfile>,
    custom: CustomLimits,
    legacy_timeout_ms: u64,
) -> RequestLimits {
    let (base_first_byte_ms, base_idle_ms, base_max_total_ms, fast_retries) = match profile {
        Some(TimeoutProfile::Interactive) => (30_000, 30_000, 120_000, 2),
        Some(TimeoutProfile::Agentic) => (180_000, 180_000, 1_800_000, 1),
        Some(TimeoutProfile::Standard) | Some(TimeoutProfile::Custom) | None => {
            (120_000, 90_000, 600_000, 2)
        }
    };
    let first_byte_ms = custom.first_byte_ms.unwrap_or(base_first_byte_ms);
    let idle_ms = custom.idle_ms.unwrap_or(base_idle_ms);
    let max_total_ms = custom
        .max_total_ms
        .unwrap_or_else(|| base_max_total_ms.max(legacy_timeout_ms));
    RequestLimits {
        first_byte: Duration::from_millis(first_byte_ms),
        idle: Duration::from_millis(idle_ms),
        max_total: Duration::from_millis(max_total_ms),
        fast_retries,
    }
}

pub fn valid_timeout_bounds(
    profile: Option<TimeoutProfile>,
    custom: CustomLimits,
    legacy_timeout_ms: u64,
) -> bool {
    let valid_first = custom
        .first_byte_ms
        .is_none_or(|v| (1_000..=3_600_000).contains(&v));
    let valid_idle = custom
        .idle_ms
        .is_none_or(|v| (1_000..=3_600_000).contains(&v));
    let valid_total = custom
        .max_total_ms
        .is_none_or(|v| (1_000..=7_200_000).contains(&v));
    if !valid_first || !valid_idle || !valid_total {
        return false;
    }
    let resolved = resolve(profile, custom, legacy_timeout_ms);
    resolved.idle <= resolved.max_total
}

#[cfg(test)]
#[path = "timeout_tests.rs"]
mod tests;
