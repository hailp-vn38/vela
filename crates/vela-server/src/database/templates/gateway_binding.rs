//! A template binding to a `gateway:<model ref>` provider: the model must be served by the catalog
//! and carry a tag the template slot accepts.

use sqlx::{Sqlite, Transaction};

use crate::database::writes::WriteError;

/// Refuses the binding unless `model_ref` names an enabled `llm_gateway_models` row whose tags
/// suit an LLM template slot. The catalog row is keyed by the model ref without `@account`.
pub(super) async fn check_gateway_model(
    tx: &mut Transaction<'_, Sqlite>,
    provider_type: &str,
    model_ref: &str,
) -> Result<(), WriteError> {
    let model_key = llm_gateway::ModelRef::parse(model_ref)
        .map_err(|_| WriteError::Invalid("invalid_provider"))?
        .model_key();
    let (enabled, tags_json): (i64, String) =
        sqlx::query_as("SELECT enabled,tags_json FROM llm_gateway_models WHERE model_ref=?")
            .bind(model_key)
            .fetch_optional(&mut **tx)
            .await
            .map_err(WriteError::Sql)?
            .ok_or(WriteError::Invalid("invalid_provider"))?;
    if provider_type != "llm" || enabled != 1 {
        return Err(WriteError::Invalid("invalid_provider"));
    }
    crate::providers::llm::validate_template_provider_capability(
        "llm",
        &format!("{{\"tags\":{tags_json}}}"),
    )
    .map_err(WriteError::Invalid)
}
