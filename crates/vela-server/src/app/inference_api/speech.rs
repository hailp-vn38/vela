//! `POST /v1/audio/speech`: decode, synthesize, then the audio bytes as they are produced.

use super::{
    error,
    respond::{self, with_request_id},
    translate::speech::decode,
};
use crate::app::AppState;
use axum::{
    body::Body,
    extract::{Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};

pub(super) async fn create(State(state): State<AppState>, request: Request) -> Response {
    let incoming = match respond::incoming(request).await {
        Ok(incoming) => incoming,
        Err(response) => return response,
    };
    let request_id = incoming.request_id;
    let (speech, format) = match decode(&incoming.body) {
        Ok(decoded) => decoded,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    let audio = match state.inference_api.speak(&incoming.caller, speech).await {
        Ok(audio) => audio,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    // Audio has no place for an error message. A failure ends the body with an I/O error, so the
    // client sees a broken transfer instead of a short file that looks complete.
    let bytes = stream::iter([Ok(format.header())]).chain(audio.map(move |item| {
        item.map(|pcm| format.encode(&pcm))
            .map_err(|_| std::io::Error::other("speech synthesis was cut"))
    }));
    let response = (
        [
            (header::CONTENT_TYPE.as_str(), format.content_type()),
            // Keeps nginx from holding the audio back.
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(bytes),
    )
        .into_response();
    with_request_id(response, &request_id)
}
