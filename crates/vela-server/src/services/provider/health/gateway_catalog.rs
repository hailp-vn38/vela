//! Provider Health catalog entries for `llm_gateway_models`: one `gateway:<model ref>` per row, with
//! its switch, and the public keys of the rows that stored settings name (those count as in use).

use std::collections::HashSet;

use ::llm_gateway::ModelRef;

use crate::{
    database::Database,
    providers::{
        config_catalog::{ProviderOrigin, ProviderRef},
        gateway_model::GATEWAY_PREFIX,
    },
};

pub(super) async fn gateway_catalog(
    database: &Database,
) -> Result<(Vec<(ProviderRef, bool)>, HashSet<String>), ()> {
    let catalog = database.gateway_health_catalog().await.map_err(|error| {
        tracing::warn!(
            subsystem = "provider_health",
            event = "gateway_catalog_read_failed",
            error = %error,
            "could not read the LLM Gateway models for Provider Health"
        );
    })?;
    let providers = catalog
        .rows
        .into_iter()
        .map(|row| {
            let provider = ProviderRef {
                origin: ProviderOrigin::Gateway,
                kind: "llm".into(),
                key: row.model_key,
            };
            (provider, row.enabled)
        })
        .collect();
    let active = catalog
        .used_refs
        .iter()
        .filter_map(|reference| {
            let raw = reference.strip_prefix(GATEWAY_PREFIX).unwrap_or(reference);
            let model = ModelRef::parse(raw).ok()?;
            Some(format!("{GATEWAY_PREFIX}{}", model.model_key()))
        })
        .collect();
    Ok((providers, active))
}

#[cfg(test)]
#[path = "gateway_catalog_tests.rs"]
mod tests;
