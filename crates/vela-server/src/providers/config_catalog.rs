//! Source-qualified provider references: a database provider key or `gateway:<model ref>`.
use crate::database::providers::Provider;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProviderOrigin {
    Database,
    /// `gateway:<model ref>`: a row of `llm_gateway_models`, not a `providers` row.
    Gateway,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ProviderRef {
    pub origin: ProviderOrigin,
    pub kind: String,
    pub key: String,
}
impl ProviderRef {
    pub fn parse(input: &str, expected_kind: Option<&str>) -> Result<Self, ()> {
        if input.starts_with(super::gateway_model::GATEWAY_PREFIX) {
            if expected_kind.is_some_and(|expected| expected != "llm") {
                return Err(());
            }
            let model_ref = super::gateway_model::parse_gateway_key(input).ok_or(())?;
            return Ok(Self {
                origin: ProviderOrigin::Gateway,
                kind: "llm".into(),
                key: model_ref.to_string(),
            });
        }
        let (origin, kind, key) = (ProviderOrigin::Database, expected_kind.unwrap_or(""), input);
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c) || c == b'.')
        {
            return Err(());
        }
        Ok(Self {
            origin,
            kind: kind.into(),
            key: key.into(),
        })
    }
    pub fn public_key(&self) -> String {
        match self.origin {
            ProviderOrigin::Database => self.key.clone(),
            ProviderOrigin::Gateway => {
                format!("{}{}", super::gateway_model::GATEWAY_PREFIX, self.key)
            }
        }
    }
}
/// The listing entry of each enabled `llm_gateway_models` row, keyed `gateway:<model ref>`, so
/// pickers that read the provider list (templates) can bind it.
pub(crate) async fn gateway_public_providers(
    database: &crate::database::Database,
) -> Vec<Provider> {
    let Ok(models) = ::llm_gateway::GatewayModels::new(Some(database.pool().clone()))
        .list()
        .await
    else {
        return Vec::new();
    };
    models
        .iter()
        .filter(|model| model.settings.enabled)
        .map(gateway_provider)
        .collect()
}

/// The provider a public key names: a `providers` row, or the `llm_gateway_models` row of a
/// `gateway:<model ref>` key, enabled or not. A pinned ref (`@account`) is not a catalog model.
pub(crate) async fn provider_by_public_key(
    database: &crate::database::Database,
    key: &str,
) -> Result<Provider, sqlx::Error> {
    let Some(model) = super::gateway_model::parse_gateway_key(key) else {
        return crate::database::providers::provider_by(database, key).await;
    };
    if model.account().is_some() {
        return Err(sqlx::Error::RowNotFound);
    }
    ::llm_gateway::GatewayModels::new(Some(database.pool().clone()))
        .get(&model)
        .await
        .map_err(|cause| sqlx::Error::Decode(Box::new(cause)))?
        .map(|model| gateway_provider(&model))
        .ok_or(sqlx::Error::RowNotFound)
}

/// A gateway model as a provider without a database id. Its public config is the model name and
/// tags; the full settings are edited on the LLM Gateway pages.
fn gateway_provider(model: &::llm_gateway::GatewayModel) -> Provider {
    let snapshot = super::gateway_model::gateway_model_snapshot(model);
    let settings = &model.settings;
    Provider {
        id: 0,
        key: snapshot.key,
        name: settings.display_name.clone(),
        kind: snapshot.kind,
        adapter: snapshot.adapter,
        config_json: serde_json::json!({
            "model": settings.model_ref.model(),
            "tags": settings.tags,
        })
        .to_string(),
        enabled: i64::from(settings.enabled),
        revision: snapshot.revision,
        created_at: 0,
        updated_at: 0,
        credential_json: None,
    }
}
#[cfg(test)]
mod tests;
