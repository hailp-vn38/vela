//! Checks a model's settings before they are written to `llm_gateway_models`.

use llm_types::LlmCapabilityTag;
use serde_json::Value;

use super::GatewayModelSettings;
use crate::{GatewayError, GatewayVendor};

/// Checks the settings and rewrites the tags to their canonical names. Returns the tags as the
/// JSON array that the row stores.
pub(super) fn prepare(settings: &mut GatewayModelSettings) -> Result<String, GatewayError> {
    if settings.model_ref.account().is_some() {
        return Err(GatewayError::ValidationFailed);
    }
    settings.tags = canonical_tags(&settings.tags)?;
    check_options(
        settings.model_ref.vendor(),
        settings.options_json.as_deref(),
    )?;
    serde_json::to_string(&settings.tags).map_err(|_| GatewayError::ValidationFailed)
}

fn canonical_tags(tags: &[String]) -> Result<Vec<String>, GatewayError> {
    tags.iter()
        .map(|tag| {
            LlmCapabilityTag::parse(tag)
                .map(|tag| tag.as_str().to_owned())
                .ok_or(GatewayError::ValidationFailed)
        })
        .collect()
}

/// `options_json` must be a JSON object whose keys the vendor reads. Muse reads only
/// `account_concurrency`, an integer from 1 to 8. The other vendors read none.
fn check_options(vendor: GatewayVendor, options_json: Option<&str>) -> Result<(), GatewayError> {
    let Some(raw) = options_json else {
        return Ok(());
    };
    let options: Value = serde_json::from_str(raw).map_err(|_| GatewayError::ValidationFailed)?;
    let object = options.as_object().ok_or(GatewayError::ValidationFailed)?;
    for (key, value) in object {
        let known = match (vendor, key.as_str()) {
            (GatewayVendor::Muse, "account_concurrency") => matches!(value.as_u64(), Some(1..=8)),
            _ => false,
        };
        if !known {
            return Err(GatewayError::ValidationFailed);
        }
    }
    Ok(())
}
