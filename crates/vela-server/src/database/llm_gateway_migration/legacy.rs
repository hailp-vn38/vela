//! Reads the legacy gateway rows (`providers` rows and config instances) and turns each into the
//! settings of the `llm_gateway_models` row it becomes. A row that cannot be converted is reported
//! as skipped; the other rows still convert.

use std::collections::BTreeMap;

use llm_types::LlmCapabilityTag;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use super::SkippedRow;
use crate::{
    config::{
        LlmInstanceConfig,
        defaults::{default_llm_timeout_ms, default_openai_base_url},
    },
    providers::llm::{
        LlmGatewayConfig,
        gateway::{
            TimeoutProfile,
            config::{CustomLimits, delegates_credentials_to_gateway, resolve},
        },
        openai::config::OpenAiConfig,
    },
    services::llm_gateway::{GatewayBinding, GatewayModelSettings, GatewayVendor, ModelRef},
};

const LLM_GATEWAY_ADAPTER: &str = "llm_gateway";
const MUSE_TAGS: [&str; 4] = ["chat", "vision", "image", "video"];

/// The settings a legacy gateway row carries, in one shape for both sources.
#[derive(Debug, Clone)]
pub(super) struct GatewayFields {
    binding: GatewayBinding,
    model: String,
    base_url_set: bool,
    timeout_ms: u64,
    timeout_profile: Option<TimeoutProfile>,
    first_byte_ms: Option<u64>,
    idle_ms: Option<u64>,
    max_total_ms: Option<u64>,
    max_tokens: Option<u32>,
    context_limit_tokens: Option<u32>,
    reasoning_effort: Option<String>,
    temperature_percent: Option<u16>,
    tags: Option<Vec<String>>,
    account_concurrency: Option<usize>,
}

/// A legacy row converted to the `llm_gateway_models` settings it becomes.
pub(super) struct LegacyRow {
    /// `llm_<key>` for a `providers` row, `config:llm:<key>` for a config instance.
    pub(super) legacy_key: String,
    /// The model row. Its `model_ref` never carries `@account`.
    pub(super) settings: GatewayModelSettings,
    /// The canonical ref the legacy row points to, with `@account` when the row pins one.
    pub(super) pinned_ref: ModelRef,
    pub(super) base_url_set: bool,
}

#[derive(Default)]
pub(super) struct Collected {
    pub(super) rows: Vec<LegacyRow>,
    pub(super) skipped: Vec<SkippedRow>,
}

/// Account key to vendor name, for the accounts that a legacy row can pin.
pub(super) async fn account_vendors(
    pool: &SqlitePool,
) -> Result<BTreeMap<String, String>, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT account_key, vendor FROM llm_gateway_accounts")
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

/// Every `providers` row that delegates to the gateway, then every gateway config instance, in
/// that order. Rows with ids are read first, so the lowest id wins a shared model ref later.
pub(super) async fn collect(
    pool: &SqlitePool,
    instances: &BTreeMap<String, LlmInstanceConfig>,
    accounts: &BTreeMap<String, String>,
) -> Result<Collected, sqlx::Error> {
    let mut collected = Collected::default();
    let rows: Vec<(i64, String, String, String, String, i64)> = sqlx::query_as(
        "SELECT id, key, name, adapter, config_json, enabled FROM providers WHERE type = 'llm' ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    for (_id, key, name, adapter, config_json, enabled) in rows {
        let Ok(value) = serde_json::from_str::<Value>(&config_json) else {
            collected.skip(&key, "config_json is not valid JSON");
            continue;
        };
        if !delegates_credentials_to_gateway(&adapter, &value) {
            continue;
        }
        let legacy_key = key.clone();
        let fields = if adapter == LLM_GATEWAY_ADAPTER {
            serde_json::from_value::<LlmGatewayConfig>(value.clone())
                .map(|cfg| {
                    let base_url_set = cfg.base_url.is_some();
                    fields_from_llm_gateway(cfg, base_url_set)
                })
                .map_err(|error| error.to_string())
        } else {
            let base_url_set = value
                .get("base_url")
                .and_then(Value::as_str)
                .is_some_and(|url| !url.trim().is_empty());
            serde_json::from_value::<OpenAiConfig>(value.clone())
                .map_err(|error| error.to_string())
                .and_then(|cfg| {
                    fields_from_openai(cfg, base_url_set)
                        .ok_or_else(|| "gateway_binding is missing".to_owned())
                })
        };
        let display = if name.trim().is_empty() {
            None
        } else {
            Some(name)
        };
        collected.push(legacy_key, fields, display, enabled != 0, accounts);
    }
    for (key, instance) in instances {
        let fields = match instance {
            LlmInstanceConfig::LlmGateway(cfg) => {
                let base_url_set = cfg.base_url.is_some();
                Ok(fields_from_llm_gateway(cfg.clone(), base_url_set))
            }
            LlmInstanceConfig::Openai(cfg) if cfg.gateway_binding.is_some() => {
                let default = default_openai_base_url();
                let base_url_set = cfg.base_url != default;
                fields_from_openai(cfg.clone(), base_url_set)
                    .ok_or_else(|| "gateway_binding is missing".to_owned())
            }
            _ => continue,
        };
        collected.push(format!("config:llm:{key}"), fields, Some(key.clone()), true, accounts);
    }
    Ok(collected)
}

impl Collected {
    fn skip(&mut self, key: &str, reason: &str) {
        self.skipped.push(SkippedRow {
            key: key.to_owned(),
            reason: reason.to_owned(),
        });
    }

    fn push(
        &mut self,
        legacy_key: String,
        fields: Result<GatewayFields, String>,
        display: Option<String>,
        enabled: bool,
        accounts: &BTreeMap<String, String>,
    ) {
        let converted = fields.and_then(|fields| convert(&legacy_key, fields, display, enabled, accounts));
        match converted {
            Ok(row) => self.rows.push(row),
            Err(reason) => self.skip(&legacy_key, &reason),
        }
    }
}

fn fields_from_llm_gateway(cfg: LlmGatewayConfig, base_url_set: bool) -> GatewayFields {
    GatewayFields {
        binding: cfg.gateway_binding,
        model: cfg.model,
        base_url_set,
        timeout_ms: cfg.timeout_ms,
        timeout_profile: cfg.timeout_profile,
        first_byte_ms: cfg.first_byte_ms,
        idle_ms: cfg.idle_ms,
        max_total_ms: cfg.max_total_ms,
        max_tokens: cfg.max_tokens,
        context_limit_tokens: cfg.context_limit_tokens,
        reasoning_effort: cfg.reasoning_effort,
        temperature_percent: cfg.temperature_percent,
        tags: cfg.tags,
        account_concurrency: cfg.account_concurrency,
    }
}

/// An `openai` row or instance counts only when it carries a `gateway_binding`.
fn fields_from_openai(cfg: OpenAiConfig, base_url_set: bool) -> Option<GatewayFields> {
    Some(GatewayFields {
        binding: cfg.gateway_binding?,
        model: cfg.model,
        base_url_set,
        timeout_ms: cfg.timeout_ms,
        timeout_profile: cfg.timeout_profile,
        first_byte_ms: cfg.first_byte_ms,
        idle_ms: cfg.idle_ms,
        max_total_ms: cfg.max_total_ms,
        max_tokens: cfg.max_tokens,
        context_limit_tokens: cfg.context_limit_tokens,
        reasoning_effort: cfg.reasoning_effort,
        temperature_percent: cfg.temperature_percent,
        tags: cfg.tags,
        account_concurrency: None,
    })
}

fn convert(
    legacy_key: &str,
    fields: GatewayFields,
    display: Option<String>,
    enabled: bool,
    accounts: &BTreeMap<String, String>,
) -> Result<LegacyRow, String> {
    let (model_ref, pinned_ref) = binding_refs(&fields.binding, &fields.model, accounts)?;
    let vendor = model_ref.vendor();
    let display_name = display.unwrap_or_else(|| model_ref.to_string());
    let custom = CustomLimits {
        first_byte_ms: fields.first_byte_ms,
        idle_ms: fields.idle_ms,
        max_total_ms: fields.max_total_ms,
    };
    let max_total_ms = fields.max_total_ms.or_else(|| {
        // The legacy `timeout_ms` raised `max_total` only above the profile's base; keep that case.
        let legacy = resolve(fields.timeout_profile, custom, fields.timeout_ms).max_total;
        let default = resolve(fields.timeout_profile, custom, default_llm_timeout_ms()).max_total;
        (legacy != default).then(|| u64::try_from(legacy.as_millis()).unwrap_or(u64::MAX))
    });
    let mut settings = GatewayModelSettings::new(model_ref.clone(), display_name);
    settings.enabled = enabled;
    settings.tags = effective_tags(vendor, fields.tags.as_deref());
    settings.context_limit_tokens = fields.context_limit_tokens;
    settings.max_tokens = fields.max_tokens;
    settings.reasoning_effort = fields.reasoning_effort;
    settings.temperature_percent = fields.temperature_percent;
    settings.timeout_profile = fields.timeout_profile.map(|profile| profile.as_str().to_owned());
    settings.first_byte_ms = narrow(fields.first_byte_ms, "first_byte_ms")?;
    settings.idle_ms = narrow(fields.idle_ms, "idle_ms")?;
    settings.max_total_ms = narrow(max_total_ms, "max_total_ms")?;
    settings.options_json = match (vendor, fields.account_concurrency) {
        (GatewayVendor::Muse, Some(concurrency)) => {
            Some(json!({ "account_concurrency": concurrency }).to_string())
        }
        _ => None,
    };
    Ok(LegacyRow {
        legacy_key: legacy_key.to_owned(),
        settings,
        pinned_ref,
        base_url_set: fields.base_url_set,
    })
}

/// The model row's ref and the ref the legacy row names. A pool binding names the row itself; an
/// account binding names the same row pinned to that account.
fn binding_refs(
    binding: &GatewayBinding,
    model: &str,
    accounts: &BTreeMap<String, String>,
) -> Result<(ModelRef, ModelRef), String> {
    if model.contains('@') {
        return Err("model name contains '@'".to_owned());
    }
    match binding {
        GatewayBinding::Pool(vendor) => {
            let model_ref = ModelRef::parse(&format!("{}/{model}", vendor.as_str()))
                .map_err(|error| error.to_string())?;
            Ok((model_ref.clone(), model_ref))
        }
        GatewayBinding::Account(account_key) => {
            let vendor = accounts
                .get(account_key)
                .ok_or_else(|| format!("account {account_key} does not exist"))?;
            let model_ref = ModelRef::parse(&format!("{vendor}/{model}"))
                .map_err(|error| error.to_string())?;
            let pinned = ModelRef::parse(&format!("{model_ref}@{account_key}"))
                .map_err(|error| error.to_string())?;
            Ok((model_ref, pinned))
        }
    }
}

/// The tags the row serves: its own valid tags, or the vendor default when it has none.
fn effective_tags(vendor: GatewayVendor, tags: Option<&[String]>) -> Vec<String> {
    let mut parsed: Vec<String> = Vec::new();
    for tag in tags.unwrap_or_default() {
        if let Some(tag) = LlmCapabilityTag::parse(tag) {
            let name = tag.as_str().to_owned();
            if !parsed.contains(&name) {
                parsed.push(name);
            }
        }
    }
    if !parsed.is_empty() {
        parsed
    } else if vendor == GatewayVendor::Muse {
        MUSE_TAGS.iter().map(|tag| (*tag).to_owned()).collect()
    } else {
        vec!["chat".to_owned()]
    }
}

fn narrow(value: Option<u64>, field: &str) -> Result<Option<u32>, String> {
    value
        .map(|value| u32::try_from(value).map_err(|_| format!("{field} is too large")))
        .transpose()
}
