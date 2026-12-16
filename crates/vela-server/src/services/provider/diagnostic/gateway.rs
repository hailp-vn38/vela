//! Diagnostic snapshots of `gateway:<model ref>` refs, read from the model catalog.

use ::llm_gateway::GatewayModels;

use super::{ProviderDiagnosticRequestError, ProviderDiagnosticService};
use crate::{
    database::DesiredProvider,
    providers::gateway_model::{gateway_model_snapshot, parse_gateway_key},
};

impl ProviderDiagnosticService {
    /// The snapshot of a `gateway:<model ref>` ref, built from its `llm_gateway_models` row. A
    /// pinned ref (`@account`) is not a catalog model and a disabled row is refused.
    pub(super) async fn gateway_snapshot(
        &self,
        key: &str,
    ) -> Result<DesiredProvider, ProviderDiagnosticRequestError> {
        let database = self
            .database
            .as_ref()
            .ok_or(ProviderDiagnosticRequestError::DatabaseUnavailable)?;
        let model = parse_gateway_key(key)
            .filter(|model| model.account().is_none())
            .ok_or(ProviderDiagnosticRequestError::NotFound)?;
        let row = GatewayModels::new(Some(database.pool().clone()))
            .get(&model)
            .await
            .map_err(|_| ProviderDiagnosticRequestError::DatabaseUnavailable)?
            .ok_or(ProviderDiagnosticRequestError::NotFound)?;
        if !row.settings.enabled {
            return Err(ProviderDiagnosticRequestError::Disabled);
        }
        Ok(gateway_model_snapshot(&row))
    }
}
