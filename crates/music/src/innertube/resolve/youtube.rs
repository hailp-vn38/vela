use std::{sync::Arc, time::Duration};

use reqwest::{StatusCode, header::USER_AGENT};
use serde_json::Value;
use url::Url;

use super::{
    Codec, Media, Mode, ResolveError, ResolveFuture, Resolved, Resolver, hls,
    profile::{ClientProfile, IOS_PRODUCER, VISIONOS, player_body},
    response::{
        check_playability, format_duration, is_not_available, itag, loudness_db, parse_u64,
        select_format,
    },
};
use crate::innertube::api::Api;

const PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const PLAYER_TIMEOUT: Duration = Duration::from_secs(8);
const FORBIDDEN_RETRY_AFTER: Duration = Duration::from_millis(1_500);

pub(crate) struct YouTube {
    api: Arc<Api>,
    http: reqwest::Client,
    player_url: String,
}

impl YouTube {
    pub(crate) fn new(api: Arc<Api>) -> Self {
        let http = api.http.clone();
        Self {
            api,
            http,
            player_url: PLAYER_URL.to_owned(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_player_url(api: Arc<Api>, player_url: String) -> Self {
        let http = api.http.clone();
        Self {
            api,
            http,
            player_url,
        }
    }

    async fn request(
        &self,
        id: &str,
        profile: ClientProfile,
        fresh: bool,
    ) -> Result<Value, ResolveError> {
        let visitor_data = self
            .api
            .visitor_data(fresh)
            .await
            .map_err(|error| ResolveError::Api(error.to_string()))?;
        let response = self
            .http
            .post(&self.player_url)
            .timeout(PLAYER_TIMEOUT)
            .header(USER_AGENT, profile.user_agent)
            .header("X-YouTube-Client-Name", profile.id)
            .header("X-YouTube-Client-Version", profile.version)
            .header("X-Goog-Visitor-Id", &visitor_data)
            .header("Origin", "https://www.youtube.com")
            .json(&player_body(id, profile, &visitor_data))
            .send()
            .await
            .map_err(|error| ResolveError::Api(error.to_string()))?;
        if !response.status().is_success() {
            return Err(ResolveError::Http(response.status()));
        }
        response
            .json::<Value>()
            .await
            .map_err(|error| ResolveError::Api(error.to_string()))
    }

    async fn resolve_with_profile(
        &self,
        id: &str,
        mode: Mode,
        profile: ClientProfile,
        fresh: bool,
    ) -> Result<Resolved, ResolveError> {
        let response = self.request(id, profile, fresh).await?;
        check_playability(&response)?;
        self.build_resolved(&response, mode, profile).await
    }

    async fn build_resolved(
        &self,
        response: &Value,
        mode: Mode,
        profile: ClientProfile,
    ) -> Result<Resolved, ResolveError> {
        let formats = response
            .pointer("/streamingData/adaptiveFormats")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        if mode == Mode::Hls {
            let manifest = response
                .pointer("/streamingData/hlsManifestUrl")
                .and_then(Value::as_str)
                .ok_or(ResolveError::NotPlayable)?;
            let (starts, urls, total) = self.load_hls(manifest, profile.user_agent).await?;
            let aac = formats.iter().find(|format| itag(format) == Some(140));
            return Ok(Resolved {
                media: Media::Segments { starts, urls },
                duration: aac.and_then(format_duration).or(Some(total)),
                loudness_db: aac.and_then(|format| loudness_db(response, format)),
                codec: Codec::Aac,
                user_agent: profile.user_agent.to_owned(),
            });
        }

        let selected = select_format(formats, profile)?;
        let url = selected
            .0
            .get("url")
            .and_then(Value::as_str)
            .ok_or(ResolveError::NotPlayable)?
            .to_owned();
        let size = selected.0.get("contentLength").and_then(parse_u64);
        Ok(Resolved {
            duration: format_duration(selected.0),
            loudness_db: loudness_db(response, selected.0),
            media: Media::File { url, size },
            codec: selected.1,
            user_agent: profile.user_agent.to_owned(),
        })
    }

    async fn load_hls(
        &self,
        manifest: &str,
        user_agent: &str,
    ) -> Result<(Vec<Duration>, Vec<String>, Duration), ResolveError> {
        let master_url = Url::parse(manifest)
            .map_err(|error| ResolveError::InvalidResponse(error.to_string()))?;
        let master = self.get_text(master_url.clone(), user_agent).await?;
        let audio_uri = hls::audio_playlist_uri(&master).ok_or(ResolveError::NotPlayable)?;
        let playlist_url = master_url
            .join(&audio_uri)
            .map_err(|error| ResolveError::InvalidResponse(error.to_string()))?;
        let playlist = self.get_text(playlist_url.clone(), user_agent).await?;
        hls::parse_media_playlist(&playlist, &playlist_url)
    }

    async fn get_text(&self, url: Url, user_agent: &str) -> Result<String, ResolveError> {
        let response = self
            .http
            .get(url)
            .timeout(PLAYER_TIMEOUT)
            .header(USER_AGENT, user_agent)
            .send()
            .await
            .map_err(|error| ResolveError::Api(error.to_string()))?;
        if !response.status().is_success() {
            return Err(ResolveError::Http(response.status()));
        }
        response
            .text()
            .await
            .map_err(|error| ResolveError::Api(error.to_string()))
    }
}

impl Resolver for YouTube {
    fn resolve(&self, id: &str, mode: Mode) -> ResolveFuture<'_> {
        let id = id.to_owned();
        Box::pin(async move {
            match self.resolve_with_profile(&id, mode, VISIONOS, false).await {
                Ok(resolved) => Ok(resolved),
                Err(ResolveError::NeedsAccount) => Err(ResolveError::NeedsAccount),
                Err(ResolveError::Refused { status, reason })
                    if is_not_available(&status, &reason) =>
                {
                    self.resolve_with_profile(&id, mode, IOS_PRODUCER, false)
                        .await
                }
                Err(ResolveError::Refused { .. }) => {
                    match self.resolve_with_profile(&id, mode, VISIONOS, true).await {
                        Err(ResolveError::Refused { status, reason })
                            if is_not_available(&status, &reason) =>
                        {
                            self.resolve_with_profile(&id, mode, IOS_PRODUCER, false)
                                .await
                        }
                        result => result,
                    }
                }
                Err(ResolveError::Http(StatusCode::FORBIDDEN)) => {
                    tokio::time::sleep(FORBIDDEN_RETRY_AFTER).await;
                    self.resolve_with_profile(&id, mode, VISIONOS, false).await
                }
                Err(error) => Err(error),
            }
        })
    }
}
