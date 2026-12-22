use std::time::Duration;

use serde_json::Value;

use super::{Codec, ResolveError, profile::ClientProfile};

pub(super) fn check_playability(response: &Value) -> Result<(), ResolveError> {
    let playability = response
        .get("playabilityStatus")
        .ok_or_else(|| ResolveError::InvalidResponse("missing playabilityStatus".into()))?;
    let status = playability
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| ResolveError::InvalidResponse("missing playability status".into()))?;
    if status == "OK" {
        return Ok(());
    }
    let reason = playability
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if status == "LOGIN_REQUIRED" || reason.to_ascii_lowercase().contains("premium") {
        return Err(ResolveError::NeedsAccount);
    }
    Err(ResolveError::Refused {
        status: status.to_owned(),
        reason,
    })
}

pub(super) fn is_not_available(status: &str, reason: &str) -> bool {
    status != "LOGIN_REQUIRED" && reason.to_ascii_lowercase().contains("not available")
}

pub(super) fn select_format(
    formats: &[Value],
    profile: ClientProfile,
) -> Result<(&Value, Codec), ResolveError> {
    let preferred = if profile.name == super::profile::IOS_PRODUCER.name {
        &[(140, Codec::Aac)][..]
    } else {
        &[(251, Codec::Opus), (140, Codec::Aac)][..]
    };
    preferred
        .iter()
        .find_map(|(target, codec)| {
            formats
                .iter()
                .find(|format| itag(format) == Some(*target))
                .map(|format| (format, *codec))
        })
        .ok_or(ResolveError::NotPlayable)
}

pub(super) fn itag(format: &Value) -> Option<u64> {
    format.get("itag").and_then(parse_u64)
}

pub(super) fn parse_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())
}

pub(super) fn format_duration(format: &Value) -> Option<Duration> {
    parse_u64(format.get("approxDurationMs")?).map(Duration::from_millis)
}

pub(super) fn loudness_db(response: &Value, format: &Value) -> Option<f32> {
    format
        .get("loudnessDb")
        .and_then(Value::as_f64)
        .or_else(|| {
            response
                .pointer("/playerConfig/audioConfig/loudnessDb")
                .and_then(Value::as_f64)
        })
        .map(|value| value as f32)
}
