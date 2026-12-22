//! Admin API integration tests.
//!
//! Verifies:
//! - Diagnostics: VAD, ASR, LLM, and TTS runtime and draft testing contracts.
//! - Providers & Templates: provider registration, mutation validation, template overrides, and read models.
//! - Credentials & MCP: encrypted secret storage, redaction, and external MCP configurations.
//! - Reminders: scheduling, replay, concurrency, quotas, and mutations.

mod support;

#[path = "admin_api/harness.rs"]
mod harness;

pub use harness::*;

#[path = "admin_api/diagnostics.rs"]
mod diagnostics;

#[path = "admin_api/providers_templates.rs"]
mod providers_templates;

#[path = "admin_api/credentials_mcp.rs"]
mod credentials_mcp;

#[path = "admin_api/web_token.rs"]
mod web_token;

#[path = "admin_api/reminders.rs"]
mod reminders;

#[path = "admin_api/system_settings.rs"]
mod system_settings;

#[path = "admin_api/device_presence.rs"]
mod device_presence;

#[path = "admin_api/provider_health_usage.rs"]
mod provider_health_usage;
