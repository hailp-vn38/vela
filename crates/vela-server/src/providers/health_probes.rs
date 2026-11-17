use std::time::Instant;

use serde_json::Value;
use url::Url;

use crate::{
    providers::registry::{HealthProbeFuture, HealthProbeRequest},
    services::provider::health::{HealthSignalKind, ProbeOutcome},
};

pub(crate) fn openai_models(request: HealthProbeRequest<'_>) -> HealthProbeFuture<'_> {
    Box::pin(async move {
        let Some(base_url) = request
            .config
            .get("base_url")
            .and_then(Value::as_str)
            .and_then(|value| Url::parse(value).ok())
        else {
            return ProbeOutcome::Unsupported {
                detail: Some("invalid_probe_configuration".into()),
            };
        };
        let Ok(url) = append_path_segment(base_url, "models") else {
            return ProbeOutcome::Unsupported {
                detail: Some("invalid_probe_configuration".into()),
            };
        };
        let mut builder = request.client.get(url);
        if let Some(credential) = request.credential {
            builder = builder.bearer_auth(credential.expose());
        } else if let Some(configured_key) = request
            .config
            .get("api_key")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            builder = builder.bearer_auth(configured_key);
        }
        probe_models(builder, request.model).await
    })
}

fn append_path_segment(mut url: Url, segment: &str) -> Result<Url, ()> {
    let mut path_segments = url.path_segments_mut().map_err(|_| ())?;
    path_segments.pop_if_empty().push(segment);
    drop(path_segments);
    Ok(url)
}

pub(crate) fn opencode_free_models(request: HealthProbeRequest<'_>) -> HealthProbeFuture<'_> {
    Box::pin(async move {
        let url = match Url::parse(crate::providers::llm::opencode_free::BASE_URL)
            .and_then(|base| base.join("models"))
        {
            Ok(url) => url,
            Err(_) => {
                return ProbeOutcome::Unsupported {
                    detail: Some("invalid_probe_configuration".into()),
                };
            }
        };
        probe_models(request.client.get(url), request.model).await
    })
}

pub(crate) fn chillaudio_health(request: HealthProbeRequest<'_>) -> HealthProbeFuture<'_> {
    Box::pin(async move {
        let Some(endpoint) = request
            .config
            .get("ws_url")
            .and_then(Value::as_str)
            .and_then(|value| Url::parse(value).ok())
        else {
            return ProbeOutcome::Unsupported {
                detail: Some("invalid_probe_configuration".into()),
            };
        };
        let Ok(url) = health_url(endpoint) else {
            return ProbeOutcome::Unsupported {
                detail: Some("health_endpoint_unsupported".into()),
            };
        };
        probe_models(request.client.get(url), None).await
    })
}

fn health_url(mut endpoint: Url) -> Result<Url, ()> {
    let scheme = match endpoint.scheme() {
        "ws" => "http".to_owned(),
        "wss" => "https".to_owned(),
        "http" | "https" => endpoint.scheme().to_owned(),
        _ => return Err(()),
    };
    endpoint.set_scheme(&scheme).map_err(|_| ())?;
    endpoint.set_path("/health");
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    Ok(endpoint)
}

async fn probe_models(
    builder: reqwest::RequestBuilder,
    expected_model: Option<&str>,
) -> ProbeOutcome {
    let started = Instant::now();
    let response = match builder.send().await {
        Ok(response) => response,
        Err(error) if error.is_timeout() => {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::Timeout,
                latency_ms: Some(elapsed_ms(started)),
                detail: None,
            };
        }
        Err(error) if error.is_connect() => {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::Unreachable,
                latency_ms: Some(elapsed_ms(started)),
                detail: None,
            };
        }
        Err(_) => {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::Unreachable,
                latency_ms: Some(elapsed_ms(started)),
                detail: None,
            };
        }
    };
    let status = response.status();
    let latency_ms = Some(elapsed_ms(started));
    if status.is_success() {
        let model_available = if expected_model.is_some() {
            response
                .json::<Value>()
                .await
                .ok()
                .and_then(|body| {
                    body.get("data")
                        .and_then(Value::as_array)
                        .map(|models| {
                            models.iter().any(|model| {
                                model.get("id").and_then(Value::as_str) == expected_model
                            })
                        })
                })
        } else {
            None
        };
        if model_available == Some(false) {
            return ProbeOutcome::Failure {
                kind: HealthSignalKind::UpstreamError,
                latency_ms,
                detail: Some("configured_model_unavailable".into()),
            };
        }
        return ProbeOutcome::Success {
            latency_ms,
            detail: None,
        };
    }
    let kind = match status.as_u16() {
        401 | 403 => HealthSignalKind::Unauthorized,
        429 => HealthSignalKind::RateLimited,
        404 => {
            return ProbeOutcome::Unsupported {
                detail: Some("probe_endpoint_unsupported".into()),
            };
        }
        500..=599 => HealthSignalKind::UpstreamError,
        _ => HealthSignalKind::Rejected,
    };
    ProbeOutcome::Failure {
        kind,
        latency_ms,
        detail: None,
    }
}

fn elapsed_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "health_probes_tests.rs"]
mod tests;
