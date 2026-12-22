//! OpenAI speech wire format: `decode` for `POST /v1/audio/speech` bodies.

use super::{invalid, unsupported};
use crate::{
    app::inference_api::speech_encoder::SpeechFormat,
    services::inference_api::{InferenceError, speech::SpeechRequest},
};
use serde_json::Value;

const MAX_INPUT_CHARS: usize = 4096;

pub(crate) fn decode(body: &Value) -> Result<(SpeechRequest, SpeechFormat), InferenceError> {
    let object = body
        .as_object()
        .ok_or(InferenceError::InvalidRequest { param: None })?;
    // Null means absent, as in the other formats.
    let field = |name: &str| object.get(name).filter(|value| !value.is_null());
    let text = |name: &'static str| match field(name) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(invalid(name)),
    };

    let model = text("model")?.ok_or(invalid("model"))?.to_owned();
    let input = text("input")?.ok_or(invalid("input"))?;
    if input.chars().count() > MAX_INPUT_CHARS || !input.chars().any(char::is_alphanumeric) {
        return Err(invalid("input"));
    }
    let voice = text("voice")?.map(str::to_owned);
    // The format's own default is `mp3`, which this server cannot encode yet. Answering with
    // another format would hand the client a file it reads as MP3.
    let format = match text("response_format")? {
        Some("wav") => SpeechFormat::Wav,
        Some("pcm") => SpeechFormat::Pcm,
        _ => return Err(unsupported("unsupported_parameter", "response_format")),
    };
    if !matches!(text("stream_format")?, None | Some("audio")) {
        return Err(unsupported("unsupported_parameter", "stream_format"));
    }
    if let Some(speed) = field("speed")
        && speed.as_f64().ok_or(invalid("speed"))? != 1.0
    {
        return Err(unsupported("unsupported_parameter", "speed"));
    }
    if text("instructions")?.is_some_and(|instructions| !instructions.trim().is_empty()) {
        return Err(unsupported("unsupported_parameter", "instructions"));
    }
    Ok((
        SpeechRequest {
            model,
            voice,
            input: input.to_owned(),
        },
        format,
    ))
}
