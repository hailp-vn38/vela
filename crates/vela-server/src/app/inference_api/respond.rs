//! Shared `/v1` answer path: read and authenticate the body, then answer with one JSON object or
//! an SSE stream. The wire format only changes the encoder.

use super::{
    error,
    router::MAX_BODY,
    translate::{Frame, FrameEncoder},
};
use crate::{
    app::admin::id,
    providers::llm::{LlmError, LlmEvent},
    services::inference_api::{
        Caller, InferenceError, invoke::map_llm_error, stream::InferenceStream,
    },
};
use axum::{
    Json,
    extract::Request,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use std::{
    collections::VecDeque,
    convert::Infallible,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// A call that passed auth and body parsing.
pub(super) struct Incoming {
    pub(super) request_id: String,
    pub(super) caller: Caller,
    pub(super) body: Value,
}

#[allow(clippy::result_large_err)] // The error is the HTTP response itself, returned once.
pub(super) async fn incoming(request: Request) -> Result<Incoming, Response> {
    let request_id = id(&request).to_owned();
    let Some(caller) = request.extensions().get::<Caller>().copied() else {
        return Err(error::response_for_id(
            &request_id,
            InferenceError::Internal,
        ));
    };
    let bytes = match axum::body::to_bytes(request.into_body(), MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return Err(error::response_for_id(
                &request_id,
                InferenceError::RequestTooLarge,
            ));
        }
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(body) => Ok(Incoming {
            request_id,
            caller,
            body,
        }),
        Err(_) => Err(error::response_for_id(
            &request_id,
            InferenceError::InvalidRequest { param: None },
        )),
    }
}

/// The error for an upstream stream that closed before `Finished`: the answer is cut, not complete.
fn truncated() -> InferenceError {
    InferenceError::Upstream(LlmError::Transient)
}

/// `into_object` gives the single JSON answer when the client did not ask for a stream.
pub(super) async fn respond<E: FrameEncoder + Send + 'static>(
    events: InferenceStream,
    encoder: E,
    streaming: bool,
    request_id: &str,
    into_object: fn(E) -> Value,
) -> Response {
    let mut events = events;
    let mut encoder = encoder;
    if !streaming {
        let mut finished = false;
        while let Some(item) = events.next().await {
            match item {
                Ok(event) => {
                    finished |= matches!(event, LlmEvent::Finished);
                    encoder.push(event);
                }
                Err(error) => {
                    return error::response_for_id(request_id, map_llm_error(error));
                }
            }
        }
        if !finished {
            return error::response_for_id(request_id, truncated());
        }
        return with_request_id(Json(into_object(encoder)).into_response(), request_id);
    }

    // C3: a failure before the first event is an HTTP error. After it, the stream reports the
    // failure in-band and the status stays 200.
    let mut pump = Pump {
        events,
        encoder,
        pending: VecDeque::new(),
        done: false,
    };
    match pump.events.next().await {
        Some(Err(error)) => {
            return error::response_for_id(request_id, map_llm_error(error));
        }
        Some(Ok(event)) => pump.accept(event),
        None => return error::response_for_id(request_id, truncated()),
    }
    let body = stream::unfold(pump, |mut pump| async move {
        loop {
            if let Some(frame) = pump.pending.pop_front() {
                return Some((Ok::<Event, Infallible>(sse_event(frame)), pump));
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
                    let frames = pump.encoder.fail(&truncated());
                    pump.pending.extend(frames);
                }
            }
        }
    });
    let sse = Sse::new(body).keep_alive(KeepAlive::new().interval(KEEP_ALIVE));
    let mut response = sse.into_response();
    // An nginx in front must pass each event on instead of filling a buffer first.
    response.headers_mut().insert(
        "x-accel-buffering",
        axum::http::HeaderValue::from_static("no"),
    );
    with_request_id(response, request_id)
}

/// Owns the event stream, the encoder and the frames not yet sent. Dropping it (client gone)
/// drops the stream, which releases the lease and counts the call once.
struct Pump<E> {
    events: InferenceStream,
    encoder: E,
    pending: VecDeque<Frame>,
    done: bool,
}

impl<E: FrameEncoder> Pump<E> {
    fn accept(&mut self, event: LlmEvent) {
        if matches!(event, LlmEvent::Finished) {
            self.done = true;
        }
        let frames = self.encoder.push(event);
        self.pending.extend(frames);
    }
}

fn sse_event(frame: Frame) -> Event {
    // Axum writes fields in call order, so the event name must come before the data.
    let event = match frame.event {
        Some(name) => Event::default().event(name),
        None => Event::default(),
    };
    event.data(frame.data)
}

pub(super) fn with_request_id(mut response: Response, request_id: &str) -> Response {
    if let Ok(value) = axum::http::HeaderValue::from_str(request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

pub(super) fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}
