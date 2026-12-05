use super::super::*;
use super::models::{exposed_models, model_view};
use crate::services::inference_api::catalog::valid_alias;
use serde::Deserialize;

#[derive(Deserialize)]
pub(in crate::app::admin) struct SetAlias {
    alias: String,
}

pub(in crate::app::admin) async fn set_alias(
    State(state): State<AppState>,
    Path(provider_key): Path<String>,
    request: Request,
) -> Response {
    let (request, body): (_, SetAlias) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !valid_alias(&body.alias) {
        return error(&request, StatusCode::UNPROCESSABLE_ENTITY, "invalid_alias");
    }
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(models) = exposed_models(&state).await else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    };
    let Some(provider_id) = models
        .iter()
        .find(|model| model.provider_key == provider_key)
        .map(|model| model.provider_id)
    else {
        return error(&request, StatusCode::NOT_FOUND, "model_not_found");
    };
    if let Err(cause) = database
        .set_inference_api_alias(provider_id, &body.alias, id(&request))
        .await
    {
        return write_error(&request, cause);
    }
    let Some(models) = exposed_models(&state).await else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    };
    match models
        .iter()
        .find(|model| model.provider_key == provider_key)
    {
        Some(model) => Json(serde_json::json!({ "model": model_view(model) })).into_response(),
        None => error(&request, StatusCode::NOT_FOUND, "model_not_found"),
    }
}

pub(in crate::app::admin) async fn delete_alias(
    State(state): State<AppState>,
    Path(provider_key): Path<String>,
    request: Request,
) -> Response {
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(models) = exposed_models(&state).await else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    };
    let Some(provider_id) = models
        .iter()
        .find(|model| model.provider_key == provider_key)
        .map(|model| model.provider_id)
    else {
        return error(&request, StatusCode::NOT_FOUND, "model_not_found");
    };
    match database
        .delete_inference_api_alias(provider_id, id(&request))
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(cause) => write_error(&request, cause),
    }
}
