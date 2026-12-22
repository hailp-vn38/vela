use std::time::Duration;

use url::Url;

use super::ResolveError;

pub(super) fn audio_playlist_uri(master: &str) -> Option<String> {
    master
        .lines()
        .filter(|line| line.starts_with("#EXT-X-MEDIA:"))
        .find_map(|line| {
            let attributes = attributes(line)?;
            (attributes.get("TYPE").is_some_and(|value| value == "AUDIO")
                && attributes
                    .get("GROUP-ID")
                    .is_some_and(|value| value == "234"))
            .then(|| attributes.get("URI").cloned())
            .flatten()
        })
}

fn attributes(line: &str) -> Option<std::collections::HashMap<String, String>> {
    let (_, attributes) = line.split_once(':')?;
    Some(
        attributes
            .split(',')
            .filter_map(|attribute| {
                let (key, value) = attribute.split_once('=')?;
                Some((key.to_owned(), value.trim_matches('"').to_owned()))
            })
            .collect(),
    )
}

pub(super) fn parse_media_playlist(
    playlist: &str,
    playlist_url: &Url,
) -> Result<(Vec<Duration>, Vec<String>, Duration), ResolveError> {
    let mut starts = Vec::new();
    let mut urls = Vec::new();
    let mut segment_duration = None;
    let mut total = Duration::ZERO;
    for line in playlist.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("#EXTINF:") {
            let seconds = value
                .split(',')
                .next()
                .and_then(|value| value.parse::<f64>().ok())
                .ok_or_else(|| {
                    ResolveError::InvalidResponse("invalid HLS segment duration".into())
                })?;
            segment_duration = Some(Duration::try_from_secs_f64(seconds).map_err(|_| {
                ResolveError::InvalidResponse("invalid HLS segment duration".into())
            })?);
        } else if !line.is_empty() && !line.starts_with('#') {
            let duration = segment_duration
                .take()
                .ok_or_else(|| ResolveError::InvalidResponse("HLS segment has no EXTINF".into()))?;
            let url = playlist_url
                .join(line)
                .map_err(|error| ResolveError::InvalidResponse(error.to_string()))?;
            starts.push(total);
            urls.push(url.to_string());
            total += duration;
        }
    }
    if urls.is_empty() {
        return Err(ResolveError::NotPlayable);
    }
    Ok((starts, urls, total))
}
