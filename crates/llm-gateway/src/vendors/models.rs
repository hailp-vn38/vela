//! Asks a vendor's own API which models an account can use.

use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::{gemini, openai_codex};
use crate::types::{GatewayError, GatewayVendor, OAuthTokenBundle};

/// One model as the vendor lists it. Limits are absent when the vendor does not report them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GatewayUpstreamModel {
    pub model: String,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_limit_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
}

/// Fetches the model list under `base_url`, sending the vendor's inference `headers`.
pub(crate) async fn fetch(
    vendor: GatewayVendor,
    base_url: &str,
    bundle: &OAuthTokenBundle,
    headers: Vec<(String, String)>,
) -> Result<Vec<GatewayUpstreamModel>, GatewayError> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default();
    let mut request = match vendor {
        GatewayVendor::Anthropic => http.get(format!("{base_url}/models?limit=1000")),
        GatewayVendor::OpenaiCodex => http.get(format!(
            "{base_url}/models?client_version={}",
            openai_codex::CODEX_VERSION
        )),
        GatewayVendor::GithubCopilot => http.get(format!("{base_url}/models")),
        GatewayVendor::Gemini => http
            .post(format!("{base_url}:fetchAvailableModels"))
            .header("X-Client-Name", "antigravity")
            .header("X-Client-Version", gemini::ANTIGRAVITY_IDE_VERSION)
            .json(&match bundle.account_context_id.as_deref() {
                Some(project) if !project.trim().is_empty() => json!({ "project": project }),
                _ => json!({}),
            }),
    }
    .bearer_auth(&bundle.access_token);
    if vendor != GatewayVendor::Gemini {
        request = request.header("Accept", "application/json");
    }
    for (name, value) in headers {
        request = request.header(name, value);
    }

    let failed = |detail: String| {
        GatewayError::OAuthExchangeFailed(format!("{}_models_{detail}", vendor.as_str()))
    };
    let response = request
        .send()
        .await
        .map_err(|e| failed(format!("error: {e}")))?;
    match response.status().as_u16() {
        200..=299 => {}
        401 => return Err(GatewayError::AccountReauthRequired),
        status => return Err(failed(format!("http_{status}"))),
    }
    let payload: Value = response
        .json()
        .await
        .map_err(|e| failed(format!("json: {e}")))?;
    parse(vendor, &payload).ok_or_else(|| failed("unexpected_payload".to_owned()))
}

/// Reads a vendor's payload, leaving out models it hides or that cannot chat. `None` when the
/// payload has no model list.
fn parse(vendor: GatewayVendor, payload: &Value) -> Option<Vec<GatewayUpstreamModel>> {
    let models = match vendor {
        GatewayVendor::Anthropic => payload["data"]
            .as_array()?
            .iter()
            .filter_map(|m| {
                model(
                    &m["id"],
                    &m["display_name"],
                    &m["max_input_tokens"],
                    &m["max_tokens"],
                )
            })
            .collect(),
        GatewayVendor::OpenaiCodex => payload["models"]
            .as_array()?
            .iter()
            .filter(|m| m["visibility"].as_str().is_none_or(|v| v == "list"))
            .filter_map(|m| {
                model(
                    &m["slug"],
                    &m["display_name"],
                    &m["context_window"],
                    &Value::Null,
                )
            })
            .collect(),
        GatewayVendor::GithubCopilot => payload["data"]
            .as_array()?
            .iter()
            .filter(|m| {
                m["capabilities"]["type"]
                    .as_str()
                    .is_none_or(|t| t == "chat")
                    && m["model_picker_enabled"].as_bool() != Some(false)
            })
            .filter_map(|m| {
                let limits = &m["capabilities"]["limits"];
                model(
                    &m["id"],
                    &m["name"],
                    &limits["max_context_window_tokens"],
                    &limits["max_output_tokens"],
                )
            })
            .collect(),
        GatewayVendor::Gemini => payload["models"]
            .as_object()?
            .iter()
            .filter(|(_, m)| m["isInternal"].as_bool() != Some(true))
            .filter_map(|(id, m)| {
                model(
                    &Value::from(id.as_str()),
                    &m["displayName"],
                    &m["maxTokens"],
                    &m["maxOutputTokens"],
                )
            })
            .collect(),
    };
    Some(models)
}

fn model(
    id: &Value,
    display_name: &Value,
    context_limit_tokens: &Value,
    max_tokens: &Value,
) -> Option<GatewayUpstreamModel> {
    let id = id.as_str().filter(|id| !id.is_empty())?;
    Some(GatewayUpstreamModel {
        model: id.to_owned(),
        display_name: display_name
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or(id)
            .to_owned(),
        context_limit_tokens: context_limit_tokens.as_u64().filter(|n| *n > 0),
        max_tokens: max_tokens.as_u64().filter(|n| *n > 0),
    })
}
