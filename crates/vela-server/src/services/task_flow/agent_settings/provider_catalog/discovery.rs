use serde_json::Value;

use crate::app::AppState;
use crate::config::{LlmInstanceConfig, OrchestratorSectionConfig, SecretString};

use super::speech::append_speech_provider_group;
use super::{ResolvedLlmProvider, default_orchestrator_provider};

pub async fn resolve_llm_provider_catalog(state: &AppState) -> Vec<ResolvedLlmProvider> {
    let orch_cfg = &state.config.orchestrator;
    let mut out = vec![default_orchestrator_provider(orch_cfg)];

    // 1. Deployment config LLM instances (`config:llm:<key>`)
    collect_config_llm_providers(state, orch_cfg, &mut out);

    // 2. Database LLM providers (`providers` table where `type='llm' AND enabled=1`)
    collect_db_llm_providers(state, orch_cfg, &mut out).await;
    super::gateway_models::collect_gateway_models(state, orch_cfg, &mut out).await;

    // 3–5. Deployment config, database, and resident TTS providers
    append_speech_provider_group(
        state,
        orch_cfg,
        &mut out,
        "tts",
        state.config.tts.timeout_ms,
        state
            .config
            .providers
            .tts
            .instances
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.adapter().to_owned(),
                    serde_json::to_value(v).unwrap_or(Value::Null),
                )
            })
            .collect(),
        state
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

    // 6–8. Deployment config, database, and resident ASR providers
    append_speech_provider_group(
        state,
        orch_cfg,
        &mut out,
        "asr",
        state.config.workers.asr.final_timeout_ms,
        state
            .config
            .providers
            .asr
            .instances
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.adapter().to_owned(),
                    serde_json::to_value(v).unwrap_or(Value::Null),
                )
            })
            .collect(),
        state
            .runtimes
            .asr
            .iter()
            .map(|(k, r)| (k.clone(), r.adapter().to_owned()))
            .collect(),
    )
    .await;

    out
}

fn collect_config_llm_providers(
    state: &AppState,
    orch_cfg: &OrchestratorSectionConfig,
    out: &mut Vec<ResolvedLlmProvider>,
) {
    let mut config_keys: Vec<&String> = state.config.providers.llm.instances.keys().collect();
    config_keys.sort();
    for key in config_keys {
        let Some(instance) = state.config.providers.llm.instances.get(key) else {
            continue;
        };
        let provider_ref = format!("config:llm:{key}");
        match instance {
            LlmInstanceConfig::Openai(openai) => {
                let api_key = (!openai.api_key.expose().trim().is_empty())
                    .then(|| SecretString::new(openai.api_key.expose().to_owned()));
                out.push(ResolvedLlmProvider {
                    provider_ref,
                    name: format!("{key} ({})", openai.model),
                    source: "config",
                    adapter: "openai".to_owned(),
                    model: openai.model.clone(),
                    base_url: openai.base_url.to_string(),
                    api_key,
                    timeout_ms: openai.timeout_ms,
                    timeout_profile: openai.timeout_profile,
                    first_byte_ms: openai.first_byte_ms,
                    idle_ms: openai.idle_ms,
                    max_total_ms: openai.max_total_ms,
                    max_tokens: openai.max_tokens.unwrap_or(orch_cfg.max_output_tokens),
                    context_limit_tokens: openai
                        .context_limit_tokens
                        .map(|v| v as usize)
                        .unwrap_or(orch_cfg.context_limit_tokens),
                    reasoning_effort: openai.reasoning_effort.clone(),
                    temperature_percent: openai.temperature_percent,
                    tags: crate::providers::llm::effective_llm_tags(openai.tags.as_deref()),
                    muse_options: None,
                    gateway_model: None,
                });
            }
            LlmInstanceConfig::OpenCodeFree(free) => {
                out.push(ResolvedLlmProvider {
                    provider_ref,
                    name: format!("{key} ({})", free.model),
                    source: "config",
                    adapter: "opencode_free".to_owned(),
                    model: free.model.clone(),
                    base_url: crate::providers::llm::opencode_free::BASE_URL.to_owned(),
                    api_key: Some(SecretString::new(
                        crate::providers::llm::opencode_free::PUBLIC_KEY,
                    )),
                    timeout_ms: free.timeout_ms,
                    timeout_profile: None,
                    first_byte_ms: None,
                    idle_ms: None,
                    max_total_ms: None,
                    max_tokens: free.max_tokens.unwrap_or(orch_cfg.max_output_tokens),
                    context_limit_tokens: free
                        .context_limit_tokens
                        .map(|v| v as usize)
                        .unwrap_or(orch_cfg.context_limit_tokens),
                    reasoning_effort: free.reasoning_effort.clone(),
                    temperature_percent: free.temperature_percent,
                    tags: crate::providers::llm::effective_llm_tags(free.tags.as_deref()),
                    muse_options: None,
                    gateway_model: None,
                });
            }
            #[cfg(feature = "qualification-providers")]
            LlmInstanceConfig::QualificationLlm(_) => {}
        }
    }
}

async fn collect_db_llm_providers(
    state: &AppState,
    orch_cfg: &OrchestratorSectionConfig,
    out: &mut Vec<ResolvedLlmProvider>,
) {
    let Some(database) = &state.database else {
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
                    resolve_db_provider_secret(state, &key, &adapter, credential_json.as_deref());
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
            muse_options: None,
            gateway_model: None,
        });
    }
}

pub(super) fn resolve_db_provider_secret(
    state: &AppState,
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
        .and_then(|s| state.secret_resolver.resolve(&s).ok())
        .map(|v| v.expose().trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(SecretString::new)
}
