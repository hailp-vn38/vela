//! `POST /v1/responses`: stateless Responses API. Same path as chat, with the Responses encoder.

use super::{
    error,
    respond::{self, unix_seconds},
    translate::{
        ResponseMeta,
        openai_responses::{Encoder, decode},
    },
};
use crate::app::AppState;
use axum::{
    extract::{Request, State},
    response::Response,
};

pub(super) async fn create(State(state): State<AppState>, request: Request) -> Response {
    let incoming = match respond::incoming(request).await {
        Ok(incoming) => incoming,
        Err(response) => return response,
    };
    let request_id = incoming.request_id;
    let decoded = match decode(&incoming.body) {
        Ok(decoded) => decoded,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    let model = match state.inference_api.resolve(&decoded.model_id).await {
        Ok(model) => model,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    let meta = ResponseMeta {
        id: format!("resp_{}", uuid::Uuid::new_v4().simple()),
        created: unix_seconds(),
        model: decoded.model_id.clone(),
    };
    let options = decoded.options;
    let events = match state
        .inference_api
        .run(&incoming.caller, &model, decoded.request)
        .await
    {
        Ok(events) => events,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    respond::respond(
        events,
        Encoder::new(meta),
        options.stream,
        &request_id,
        Encoder::into_object,
    )
    .await
}
