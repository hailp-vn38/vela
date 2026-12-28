use std::time::Duration;

use reqwest::{StatusCode, Url, header};

const STALL_TIMEOUT: Duration = Duration::from_secs(20);

pub(super) enum Download {
    Bytes(Vec<u8>, Url),
    Forbidden,
}

struct RequestError {
    message: String,
    fallback_host: bool,
}

pub(super) async fn download(
    client: &reqwest::Client,
    url: &Url,
    range: Option<(u64, u64)>,
    user_agent: &str,
) -> Result<Download, String> {
    match request(client, url, range, user_agent).await {
        Ok(Download::Forbidden) => Ok(Download::Forbidden),
        Ok(Download::Bytes(bytes, _)) => Ok(Download::Bytes(bytes, url.clone())),
        Err(primary_error) if primary_error.fallback_host => {
            let Some(host) = googlevideo_fallback_host(url) else {
                return Err(primary_error.message);
            };
            let mut fallback = url.clone();
            if fallback.set_host(Some(&host)).is_err() {
                return Err(primary_error.message);
            }
            request(client, &fallback, range, user_agent)
                .await
                .map(|result| match result {
                    Download::Bytes(bytes, _) => Download::Bytes(bytes, fallback),
                    Download::Forbidden => Download::Forbidden,
                })
                .map_err(|error| error.message)
        }
        Err(error) => Err(error.message),
    }
}

async fn request(
    client: &reqwest::Client,
    url: &Url,
    range: Option<(u64, u64)>,
    user_agent: &str,
) -> Result<Download, RequestError> {
    let mut request = client
        .get(url.clone())
        .header(header::USER_AGENT, user_agent)
        .timeout(STALL_TIMEOUT);
    if let Some((start, end)) = range {
        request = request.header(header::RANGE, format!("bytes={start}-{end}"));
    }

    let response = request.send().await.map_err(|error| RequestError {
        message: error.to_string(),
        fallback_host: error.is_connect() || error.is_timeout(),
    })?;
    if response.status() == StatusCode::FORBIDDEN {
        return Ok(Download::Forbidden);
    }
    if !response.status().is_success() {
        return Err(RequestError {
            message: format!("HTTP status {}", response.status()),
            fallback_host: false,
        });
    }
    if range.is_some() && response.status() != StatusCode::PARTIAL_CONTENT {
        return Err(RequestError {
            message: "server did not honor byte range".into(),
            fallback_host: false,
        });
    }

    let bytes = tokio::time::timeout(STALL_TIMEOUT, response.bytes())
        .await
        .map_err(|_| RequestError {
            message: "response stalled for 20 seconds".into(),
            fallback_host: true,
        })?
        .map_err(|error| RequestError {
            message: error.to_string(),
            fallback_host: true,
        })?;
    Ok(Download::Bytes(bytes.to_vec(), url.clone()))
}

pub(super) fn googlevideo_fallback_host(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    if !host.ends_with(".googlevideo.com") {
        return None;
    }

    let query = url.query_pairs().collect::<Vec<_>>();
    let fvip = query
        .iter()
        .find_map(|(key, value)| (key == "fvip").then_some(value.as_ref()))?;
    if fvip.is_empty() || !fvip.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let mn = query
        .iter()
        .find_map(|(key, value)| (key == "mn").then_some(value.to_string()))
        .or_else(|| {
            url.path_segments()?
                .collect::<Vec<_>>()
                .windows(2)
                .find_map(|pair| {
                    (pair[0] == "mn").then(|| pair[1].replace("%2C", ",").replace("%2c", ","))
                })
        })?;
    let cluster = mn.split(',').nth(1)?;
    if !cluster.starts_with("sn-")
        || !cluster
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }

    let fallback = format!("rr{fvip}---{cluster}.googlevideo.com");
    (fallback != host).then_some(fallback)
}
