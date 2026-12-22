use serde_json::Value;

use crate::config::{OrchestratorSectionConfig, SecretString};
use crate::services::task_flow::TaskFlowContext;

use super::speech::append_speech_provider_group;
use super::{ResolvedLlmProvider, unconfigured_provider};

/// Every provider agents can use. The first entry is the LLM an agent gets when the Admin web chose
/// none for it: the server default (ADR 0171), or [`unconfigured_provider`] without a usable one.
pub async fn resolve_llm_provider_catalog(context: &TaskFlowContext) -> Vec<ResolvedLlmProvider> {
    let orch_cfg = &context.config.orchestrator;
    let mut out = Vec::new();

    // 1. Database LLM providers (`providers` table where `type='llm' AND enabled=1`)
    collect_db_llm_providers(context, orch_cfg, &mut out).await;
    // 2. Enabled Gateway Models
    super::gateway_models::collect_gateway_models(context, orch_cfg, &mut out).await;
    let default_ref =
        crate::services::news::llm::default_provider_ref(context.database.as_deref()).await;
    put_default_first(&mut out, &default_ref, orch_cfg);

    // 3–5. Database and resident TTS providers
    append_speech_provider_group(
        context,
        orch_cfg,
        &mut out,
        "tts",
        context.config.tts.timeout_ms,
        context
            .runtimes
            .tts
            .iter()
            .map(|(k, r)| {
                let prov = r.provider();
                let adapter = prov.adapter();
                if adapter == "unavailable" {
                    return (k.clone(), adapter.to_owned());
                }
                let model_base = prov.model_id().unwrap_or(adapter);
                let voice = r
                    .binding()
                    .voice()
                    .map(str::trim)
                    .filter(|voice| !voice.is_empty());
                let model_spec = if let Some(voice) = voice {
                    format!("{model_base}:{voice}")
                } else {
                    model_base.to_owned()
                };
                (k.clone(), format!("{adapter}|{model_spec}"))
            })
            .collect(),
    )
    .await;

    // 6–8. Database and resident ASR providers
    append_speech_provider_group(
        context,
        orch_cfg,
        &mut out,
        "asr",
        context.config.workers.asr.final_timeout_ms,
        context
            .runtimes
            .asr
            .iter()
            .map(|(k, r)| (k.clone(), r.adapter().to_owned()))
            .collect(),
    )
    .await;

    out
}

fn put_default_first(
    out: &mut Vec<ResolvedLlmProvider>,
    default_ref: &str,
    orch_cfg: &OrchestratorSectionConfig,
) {
    let default = out
        .iter()
        .position(|p| p.provider_ref == default_ref && p.supports_tag("chat"))
        .map(|index| out.remove(index))
        .unwrap_or_else(|| unconfigured_provider(orch_cfg));
    out.insert(0, default);
}

async fn collect_db_llm_providers(
    context: &TaskFlowContext,
    orch_cfg: &OrchestratorSectionConfig,
    out: &mut Vec<ResolvedLlmProvider>,
) {
    let Some(database) = &context.database else {
        return;
    };
    let Ok(rows) = crate::database::providers::enabled::of_type(database.pool(), "llm").await
    else {
        return;
    };

    for (key, name, adapter, config_json, credential_json) in rows {
        let Ok(parsed) = serde_json::from_str::<Value>(&config_json) else {
            continue;
        };
        let model = parsed
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let Some(model) = model else {
            continue;
        };
        let timeout_ms = parsed
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(orch_cfg.request_timeout_ms);
        let timeout_profile = parsed
            .get("timeout_profile")
            .and_then(Value::as_str)
            .and_then(crate::providers::llm::timeout::TimeoutProfile::parse);
        let first_byte_ms = parsed.get("first_byte_ms").and_then(Value::as_u64);
        let idle_ms = parsed.get("idle_ms").and_then(Value::as_u64);
        let max_total_ms = parsed.get("max_total_ms").and_then(Value::as_u64);
        let max_tokens = parsed
            .get("max_tokens")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(orch_cfg.max_output_tokens);
        let context_limit_tokens = parsed
            .get("context_limit_tokens")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(orch_cfg.context_limit_tokens);
        let reasoning_effort = parsed
            .get("reasoning_effort")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let temperature_percent = parsed
            .get("temperature_percent")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok());

        let (base_url, api_key) = match adapter.as_str() {
            "openai" => {
                let Some(url) = parsed
                    .get("base_url")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                else {
                    continue;
                };
                let resolved_key =
                    resolve_db_provider_secret(context, &key, &adapter, credential_json.as_deref());
                (url, resolved_key)
            }
            "opencode_free" => (
                crate::providers::llm::opencode_free::BASE_URL.to_owned(),
                Some(SecretString::new(
                    crate::providers::llm::opencode_free::PUBLIC_KEY,
                )),
            ),
            _ => continue,
        };

        let tags = crate::providers::llm::llm_config_tags(&config_json);

        out.push(ResolvedLlmProvider {
            provider_ref: key,
            name,
            source: "database",
            adapter,
            model,
            base_url,
            api_key,
            timeout_ms,
            timeout_profile,
            first_byte_ms,
            idle_ms,
            max_total_ms,
            max_tokens,
            context_limit_tokens,
            reasoning_effort,
            temperature_percent,
            tags,
            gateway_model: None,
        });
    }
}

pub(super) fn resolve_db_provider_secret(
    context: &TaskFlowContext,
    key: &str,
    adapter: &str,
    credential_json: Option<&str>,
) -> Option<SecretString> {
    let secret_ref = crate::database::credentials::reference(
        &format!("provider:{key}"),
        credential_json,
        crate::database::secrets::provider_secret_env(key, adapter),
    );
    secret_ref
        .and_then(|r| crate::database::secrets::SecretRef::parse(r).ok())
        .and_then(|s| context.secret_resolver.resolve(&s).ok())
        .map(|v| v.expose().trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(SecretString::new)
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
