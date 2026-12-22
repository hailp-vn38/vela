//! Read-only adapter descriptor and metadata-only bootstrap discovery endpoints.

use super::*;
use crate::providers::{
    AdapterSummary, ProviderInspectError, ProviderType, compiled_provider_adapter_registry,
};
use axum::extract::RawQuery;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BootstrapRequest {
    selection: Value,
    api_key: Option<crate::database::secrets::SecretValue>,
    saved_credential: Option<crate::services::test_credentials::SavedCredential>,
}

#[derive(serde::Serialize)]
struct AdapterListItem {
    #[serde(flatten)]
    summary: AdapterSummary,
    /// `None` for adapters without local model files; `Some(false)` until the Model Package is
    /// downloaded, and no provider can be created on it before then (ADR 0171).
    model_installed: Option<bool>,
}

pub(in crate::app::admin) async fn list_provider_adapters(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
    request: Request,
) -> Response {
    let provider_type = match parse_type_filter(query.as_deref()) {
        Ok(provider_type) => provider_type,
        Err(()) => return error(&request, StatusCode::BAD_REQUEST, "validation_failed"),
    };
    let registry = compiled_provider_adapter_registry();
    let items: Vec<AdapterListItem> = registry
        .list(provider_type)
        .map(|descriptor| AdapterListItem {
            model_installed: state.model_providers.packages.installed(descriptor.adapter),
            summary: descriptor.into(),
        })
        .collect();
    Json(serde_json::json!({"items": items})).into_response()
}

fn parse_type_filter(query: Option<&str>) -> Result<Option<ProviderType>, ()> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut provider_type = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if key != "type" || provider_type.is_some() {
            return Err(());
        }
        provider_type = ProviderType::parse(&value);
        if provider_type.is_none() {
            return Err(());
        }
    }
    Ok(provider_type)
}

pub(in crate::app::admin) async fn get_provider_adapter(
    Path(adapter): Path<String>,
    request: Request,
) -> Response {
    match compiled_provider_adapter_registry().get(&adapter) {
        Some(descriptor) => Json(descriptor).into_response(),
        None => error(&request, StatusCode::NOT_FOUND, "not_found"),
    }
}

pub(in crate::app::admin) async fn get_provider_capabilities(
    State(state): State<AppState>,
    Path(key): Path<String>,
    request: Request,
) -> Response {
    let database = match database(&state) {
        Ok(database) => database,
        Err(response) => return response,
    };
    let provider = database.provider_capability_identity(&key).await;
    let (provider_id, adapter, kind, revision) = match provider {
        Ok(provider) => provider,
        Err(sqlx::Error::RowNotFound) => {
            return error(&request, StatusCode::NOT_FOUND, "not_found");
        }
        Err(error_value) => return sql_error(&request, &error_value),
    };
    if let Some(manager) = &state.model_providers.runtime_manager {
        let Some(capabilities) = manager.ready_capabilities(provider_id, revision) else {
            return error(
                &request,
                StatusCode::CONFLICT,
                "provider_runtime_not_loaded",
            );
        };
        return Json(serde_json::json!({
            "provider_key": key, "capabilities": capabilities,
            "runtime": { "runtime_status":"loaded", "tested_provider_id":provider_id,
                "tested_revision":revision, "runtime_matches_desired":true, "requires_restart":false }
        })).into_response();
    }
    let Some(snapshot) = state.model_providers.database_snapshot.as_deref() else {
        return error(
            &request,
            StatusCode::CONFLICT,
            "provider_runtime_not_loaded",
        );
    };
    let runtime = snapshot.runtime_state(&key, revision);
    if !matches!(
        runtime.status,
        crate::providers::DatabaseRuntimeStatus::Loaded
    ) {
        return error(
            &request,
            StatusCode::CONFLICT,
            "provider_runtime_not_loaded",
        );
    }
    let Some(descriptor) = compiled_provider_adapter_registry().get(&adapter) else {
        return error(
            &request,
            StatusCode::CONFLICT,
            "provider_runtime_not_loaded",
        );
    };
    if descriptor.provider_type.as_str() != kind {
        return error(
            &request,
            StatusCode::CONFLICT,
            "provider_runtime_not_loaded",
        );
    }
    Json(serde_json::json!({
        "provider_key": key,
        "capabilities": descriptor.capabilities,
        "runtime": {
            "runtime_status": "loaded",
            "runtime_matches_desired": runtime.desired_revision == revision,
            "requires_restart": runtime.desired_revision != revision,
        }
    }))
    .into_response()
}

pub(in crate::app::admin) async fn discover_provider_capabilities(
    Path(adapter): Path<String>,
    request: Request,
) -> Response {
    let (request, body): (_, BootstrapRequest) = match json(request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let registry = compiled_provider_adapter_registry();
    if registry.get(&adapter).is_none() {
        return error(&request, StatusCode::NOT_FOUND, "not_found");
    }
    if body.api_key.is_some() || body.saved_credential.is_some() {
        return error(&request, StatusCode::BAD_REQUEST, "credential_invalid");
    }
    match registry.discover(&adapter, &body.selection) {
        Ok(capabilities) => Json(capabilities).into_response(),
        Err(ProviderInspectError::InvalidSelection) => error(
            &request,
            StatusCode::BAD_REQUEST,
            "capability_discovery_invalid",
        ),
        Err(ProviderInspectError::RemoteUnavailable) => error(
            &request,
            StatusCode::BAD_GATEWAY,
            "capability_discovery_unavailable",
        ),
        Err(ProviderInspectError::Unsupported) => error(
            &request,
            StatusCode::CONFLICT,
            "capability_discovery_unsupported",
        ),
    }
}
