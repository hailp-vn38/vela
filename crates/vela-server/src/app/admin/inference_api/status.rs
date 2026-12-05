use super::super::*;
use super::models::exposed_models;

pub(in crate::app::admin) async fn status(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let key_count = match database.count_active_inference_api_keys().await {
        Ok(count) => count,
        Err(cause) => return sql_error(&request, &cause),
    };
    let Some(models) = exposed_models(&state).await else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    };
    let enabled = state.config.api.enabled && state.config.api.inference_api_enabled;
    Json(serde_json::json!({
        "status": {
            "enabled": enabled,
            "base_path": "/v1",
            "key_count": key_count,
            "model_count": models.len(),
        },
    }))
    .into_response()
}
