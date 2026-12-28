use std::{sync::Arc, time::Duration};

use reqwest::Url;
use tokio::runtime::Handle;

use crate::innertube::resolve::{Codec, Media, Mode, ResolveError, Resolved, Resolver};

use super::buffer::{Buffer, FileSource, Refresh, Source};

pub(super) struct Prepared {
    pub(super) buffer: Buffer,
    pub(super) codec: Codec,
    pub(super) segments: Vec<Duration>,
    pub(super) duration: Option<Duration>,
    pub(super) loudness_db: Option<f32>,
}

pub(super) fn prepare<R: Resolver + 'static>(
    rt: &Handle,
    http: &reqwest::Client,
    resolver: &Arc<R>,
    track_id: &str,
    mode: Mode,
    resolved: Resolved,
    head_only: bool,
) -> Result<Prepared, String> {
    let refresh = refresh(resolver, track_id.to_owned(), mode);
    let Resolved {
        media,
        codec,
        duration,
        loudness_db,
        user_agent,
    } = resolved;
    let (source, segments) = match media {
        Media::File { url, size } => (
            Source::File(FileSource {
                url: Url::parse(&url).map_err(|error| error.to_string())?,
                size: size.ok_or_else(|| "file stream has no content length".to_owned())?,
            }),
            Vec::new(),
        ),
        Media::Segments { starts, urls } => (
            Source::Segments(
                urls.into_iter()
                    .map(|url| Url::parse(&url).map_err(|error| error.to_string()))
                    .collect::<Result<_, _>>()?,
            ),
            starts,
        ),
    };
    let refresh = match &source {
        Source::File(_) => refresh,
        Source::Segments(_) => None,
    };
    let buffer = Buffer::new(rt, http.clone(), source, user_agent, refresh, head_only);
    Ok(Prepared {
        buffer,
        codec,
        segments,
        duration,
        loudness_db,
    })
}

fn refresh<R: Resolver + 'static>(
    resolver: &Arc<R>,
    track_id: String,
    mode: Mode,
) -> Option<Refresh> {
    let resolver = Arc::clone(resolver);
    Some(Arc::new(move || {
        let resolver = Arc::clone(&resolver);
        let track_id = track_id.clone();
        Box::pin(async move {
            match resolver
                .resolve(&track_id, mode)
                .await
                .map_err(resolve_error)?
            {
                Resolved {
                    media: Media::File { url, size },
                    ..
                } => Ok(FileSource {
                    url: Url::parse(&url).map_err(|error| error.to_string())?,
                    size: size
                        .ok_or_else(|| "refreshed stream has no content length".to_owned())?,
                }),
                _ => Err("resolver returned a non-file stream during refresh".into()),
            }
        })
    }))
}

pub(super) fn resolve_error(error: ResolveError) -> String {
    error.to_string()
}
