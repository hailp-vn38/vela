use super::{gateway_error, *};
use crate::services::pool_models::PoolModels;
use ::llm_gateway::GatewayVendor;

fn pool_models(state: &AppState) -> PoolModels<'_> {
    PoolModels::new(
        &state.llm_gateway_hub,
        state
            .database
            .as_deref()
            .map(crate::database::Database::pool),
    )
}

pub(in crate::app::admin) async fn list_vendors(State(state): State<AppState>) -> Response {
    let vendors = pool_models(&state).list_vendors_detailed().await;
    Json(serde_json::json!({ "vendors": vendors })).into_response()
}

pub(in crate::app::admin) async fn get_pool_detail(
    State(state): State<AppState>,
    Path(vendor_raw): Path<String>,
    request: Request,
) -> Response {
    let Some(vendor) = GatewayVendor::parse(&vendor_raw) else {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_vendor");
    };
    match pool_models(&state).get_pool_detail(vendor).await {
        Ok(pool) => Json(serde_json::json!({ "pool": pool })).into_response(),
        Err(err) => gateway_error(&request, err),
    }
}

/// The models the vendor itself lists, not the rows of `llm_gateway_models`.
pub(in crate::app::admin) async fn list_upstream_models(
    State(state): State<AppState>,
    Path(vendor_raw): Path<String>,
    request: Request,
) -> Response {
    let Some(vendor) = GatewayVendor::parse(&vendor_raw) else {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_vendor");
    };
    match state.llm_gateway_hub.list_upstream_models(vendor).await {
        Ok(models) => Json(serde_json::json!({ "models": models })).into_response(),
        Err(err) => gateway_error(&request, err),
    }
}
