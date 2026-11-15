use reqwest::{
    StatusCode,
    header::{HeaderMap, RETRY_AFTER},
};

use crate::providers::llm::LlmError;

/// Classify only structured status/headers; never expose or parse upstream error text.
pub(super) fn classify_status(status: StatusCode, headers: &HeaderMap) -> LlmError {
    match status.as_u16() {
        401 | 403 => LlmError::Unauthorized,
        429 => LlmError::RateLimited {
            retry_after_secs: headers.get(RETRY_AFTER).and_then(|value| {
                let value = value.to_str().ok()?;
                (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| value.parse().ok())
                    .flatten()
            }),
        },
        408 | 504 => LlmError::Timeout,
        500..=599 => LlmError::Transient,
        400..=499 => LlmError::Rejected,
        _ => LlmError::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_status_classification() {
        for (status, expected) in [
            (401, LlmError::Unauthorized),
            (403, LlmError::Unauthorized),
            (
                429,
                LlmError::RateLimited {
                    retry_after_secs: None,
                },
            ),
            (408, LlmError::Timeout),
            (504, LlmError::Timeout),
            (500, LlmError::Transient),
            (502, LlmError::Transient),
            (503, LlmError::Transient),
            (599, LlmError::Transient),
            (400, LlmError::Rejected),
            (404, LlmError::Rejected),
            (422, LlmError::Rejected),
        ] {
            assert_eq!(
                classify_status(StatusCode::from_u16(status).unwrap(), &HeaderMap::new()),
                expected
            );
        }
    }

    #[test]
    fn openai_retry_after_accepts_only_delta_seconds() {
        for (value, expected) in [
            (None, None),
            (Some("12"), Some(12)),
            (Some("0"), Some(0)),
            (Some("later"), None),
            (Some("-1"), None),
            (Some("+1"), None),
            (Some("1.5"), None),
            (Some(""), None),
            (Some("Wed, 21 Oct 2015 07:28:00 GMT"), None),
            (Some("18446744073709551616"), None),
        ] {
            let mut headers = HeaderMap::new();
            if let Some(value) = value {
                headers.insert(RETRY_AFTER, value.parse().unwrap());
            }
            assert_eq!(
                classify_status(StatusCode::TOO_MANY_REQUESTS, &headers),
                LlmError::RateLimited {
                    retry_after_secs: expected
                }
            );
        }
    }
}
