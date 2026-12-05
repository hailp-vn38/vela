use super::super::*;
use crate::services::inference_api::catalog::ApiModel;
use serde_json::Value;

pub(super) fn model_view(model: &ApiModel) -> Value {
    serde_json::json!({
        "model_id": model.model_id,
        "alias": model.alias,
        "vendor": model.vendor.as_str(),
        "model": model.model,
        "provider_key": model.provider_key,
        "display_name": model.display_name,
        "enabled": true,
        "tags": model.tags,
    })
}

/// The exposed catalog, or `None` when it cannot be read. The caller answers with an error,
/// since a request borrow must not be held across this await.
pub(super) async fn exposed_models(state: &AppState) -> Option<Vec<ApiModel>> {
    state.inference_api.models().await.ok()
}

pub(in crate::app::admin) async fn list_models(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let Some(models) = exposed_models(&state).await else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    };
    Json(serde_json::json!({
        "models": models.iter().map(model_view).collect::<Vec<_>>(),
    }))
    .into_response()
}
