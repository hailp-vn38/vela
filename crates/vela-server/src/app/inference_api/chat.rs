//! `POST /v1/chat/completions`: decode, resolve, run, then one JSON object or an SSE stream.

use super::{
    error,
    router::MAX_BODY,
    translate::{
        Frame,
        openai_chat::{Encoder, ResponseMeta, decode},
    },
};
use crate::{
    app::{AppState, admin::id},
    providers::llm::LlmEvent,
    services::inference_api::{
        Caller, InferenceError, invoke::map_llm_error, stream::InferenceStream,
    },
};
use axum::{
    extract::{Request, State},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::{StreamExt, stream};
use std::{
    collections::VecDeque,
    convert::Infallible,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(super) async fn create(State(state): State<AppState>, request: Request) -> Response {
    let request_id = id(&request).to_owned();
    let Some(caller) = request.extensions().get::<Caller>().copied() else {
        return error::response_for_id(&request_id, InferenceError::Internal);
    };
    let bytes = match axum::body::to_bytes(request.into_body(), MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return error::response_for_id(&request_id, InferenceError::RequestTooLarge),
    };
    let Ok(body) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return error::response_for_id(&request_id, InferenceError::InvalidRequest { param: None });
    };
    let decoded = match decode(&body) {
        Ok(decoded) => decoded,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    let model = match state.inference_api.resolve(&decoded.model_id).await {
        Ok(model) => model,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };
    let meta = ResponseMeta {
        id: format!("chatcmpl-{}", uuid::Uuid::new_v4().simple()),
        created: unix_seconds(),
        model: decoded.model_id.clone(),
    };
    let options = decoded.options;
    let mut events = match state
        .inference_api
        .run(&caller, &model, decoded.request)
        .await
    {
        Ok(events) => events,
        Err(cause) => return error::response_for_id(&request_id, cause),
    };

    if !options.stream {
        let mut encoder = Encoder::new(meta, &options);
        while let Some(item) = events.next().await {
            match item {
                Ok(event) => {
                    encoder.push(event);
                }
                Err(error) => return error::response_for_id(&request_id, map_llm_error(error)),
            }
        }
        let object = encoder.into_object();
        return with_request_id((axum::Json(object)).into_response(), &request_id);
    }

    // C3: a failure before the first event is an HTTP error. After it, the stream reports the
    // failure in-band and the status stays 200.
    let mut pump = Pump {
        events,
        encoder: Encoder::new(meta, &options),
        pending: VecDeque::new(),
        done: false,
    };
    match pump.events.next().await {
        Some(Err(error)) => return error::response_for_id(&request_id, map_llm_error(error)),
        Some(Ok(event)) => pump.accept(event),
        None => {
            pump.done = true;
            let frames = pump.encoder.finish();
            pump.pending.extend(frames);
        }
    }
    let body = stream::unfold(pump, |mut pump| async move {
        loop {
            if let Some(frame) = pump.pending.pop_front() {
                return Some((Ok::<Event, Infallible>(Event::default().data(frame.data)), pump));
            }
            if pump.done {
                return None;
            }
            match pump.events.next().await {
                Some(Ok(event)) => pump.accept(event),
                Some(Err(error)) => {
                    pump.done = true;
                    let frames = pump.encoder.fail(&map_llm_error(error));
                    pump.pending.extend(frames);
                }
                None => {
                    pump.done = true;
                    let frames = pump.encoder.finish();
                    pump.pending.extend(frames);
                }
            }
        }
    });
    let sse = Sse::new(body).keep_alive(KeepAlive::new().interval(KEEP_ALIVE));
    with_request_id(sse.into_response(), &request_id)
}

/// Owns the event stream, the encoder and the frames not yet sent. Dropping it (client gone)
/// drops the stream, which releases the lease and counts the call once.
struct Pump {
    events: InferenceStream,
    encoder: Encoder,
    pending: VecDeque<Frame>,
    done: bool,
}

impl Pump {
    fn accept(&mut self, event: LlmEvent) {
        if matches!(event, LlmEvent::Finished) {
            self.done = true;
        }
        let frames = self.encoder.push(event);
        self.pending.extend(frames);
    }
}

fn with_request_id(mut response: Response, request_id: &str) -> Response {
    if let Ok(value) = axum::http::HeaderValue::from_str(request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}
