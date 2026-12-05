use super::super::*;
use crate::services::inference_api::keys::issue;
use axum::extract::Query;
use serde_json::Value;

#[derive(Deserialize)]
pub(in crate::app::admin) struct KeysQuery {
    #[serde(default)]
    include_revoked: bool,
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct CreateKey {
    name: String,
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct PatchKey {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

/// A name is 1 to 64 characters, not blank, and holds no control characters.
fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.chars().count())
        && !name.trim().is_empty()
        && !name.chars().any(char::is_control)
}

fn key_view(row: &crate::database::inference_api::KeyRow) -> Value {
    serde_json::json!({
        "id": row.id,
        "name": row.name,
        "key_prefix": row.key_prefix,
        "enabled": row.enabled != 0,
        "revision": row.revision,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "last_used_at": row.last_used_at,
        "revoked_at": row.revoked_at,
    })
}

pub(in crate::app::admin) async fn list_keys(
    State(state): State<AppState>,
    Query(query): Query<KeysQuery>,
    request: Request,
) -> Response {
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match database
        .list_inference_api_keys(query.include_revoked)
        .await
    {
        Ok(rows) => Json(serde_json::json!({
            "keys": rows.iter().map(key_view).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(cause) => sql_error(&request, &cause),
    }
}

pub(in crate::app::admin) async fn create_key(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let (request, body): (_, CreateKey) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if !valid_name(&body.name) {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_name");
    }
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let issued = issue();
    match database
        .create_inference_api_key(&body.name, &issued.prefix, &issued.hash, id(&request))
        .await
    {
        Ok(row) => {
            state.inference_api.invalidate_keys().await;
            (
                StatusCode::CREATED,
                Json(serde_json::json!({ "key": key_view(&row), "secret": issued.secret })),
            )
                .into_response()
        }
        Err(cause) => write_error(&request, cause),
    }
}

pub(in crate::app::admin) async fn patch_key(
    State(state): State<AppState>,
    Path(key_id): Path<i64>,
    request: Request,
) -> Response {
    let (request, body): (_, PatchKey) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let expected = match expected(request.headers()) {
        Ok(v) => v,
        Err(c) => return error(&request, StatusCode::BAD_REQUEST, c),
    };
    if body.name.as_deref().is_some_and(|name| !valid_name(name)) {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_name");
    }
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match database
        .update_inference_api_key(
            key_id,
            expected,
            body.name.as_deref(),
            body.enabled,
            id(&request),
        )
        .await
    {
        Ok(row) => {
            state.inference_api.invalidate_keys().await;
            Json(serde_json::json!({ "key": key_view(&row) })).into_response()
        }
        Err(cause) => write_error(&request, cause),
    }
}

pub(in crate::app::admin) async fn revoke_key(
    State(state): State<AppState>,
    Path(key_id): Path<i64>,
    request: Request,
) -> Response {
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    match database
        .revoke_inference_api_key(key_id, id(&request))
        .await
    {
        Ok(()) => {
            state.inference_api.invalidate_keys().await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(cause) => write_error(&request, cause),
    }
}
