use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use crate::{CatalogError, Item, Page, SearchKind, Target, Track, TrackId, innertube::Api};

pub struct Catalog {
    api: Arc<Api>,
}

impl Catalog {
    pub fn new(http: reqwest::Client, cache_dir: PathBuf) -> Self {
        Self {
            api: Arc::new(Api::new(http, cache_dir)),
        }
    }

    pub async fn search(&self, query: &str, kind: SearchKind) -> Result<Vec<Item>, CatalogError> {
        let mut body = json!({ "query": query });
        if let Some(params) = search_params(kind) {
            body["params"] = params.into();
        }
        let response = self.api.post("search", body, None).await?;
        Ok(crate::innertube::parse::parse_search(&response, kind))
    }

    pub async fn open(&self, target: &Target) -> Result<Page, CatalogError> {
        let browse_id = match target {
            Target::Album(id) | Target::Playlist(id) | Target::Artist(id) => id,
            Target::Home => "FEmusic_home",
            Target::Charts => "FEmusic_charts",
        };
        let response = self
            .api
            .post("browse", json!({ "browseId": browse_id }), None)
            .await?;
        Ok(match target {
            Target::Album(_) => crate::innertube::parse::parse_album(&response),
            Target::Playlist(_) => crate::innertube::parse::parse_playlist(&response),
            Target::Artist(_) => crate::innertube::parse::parse_artist(&response),
            Target::Home => crate::innertube::parse::parse_home(&response),
            Target::Charts => crate::innertube::parse::parse_charts(&response),
        })
    }

    /// Phần kế tiếp của trang có `continuation`.
    pub async fn more(&self, continuation: &str) -> Result<Page, CatalogError> {
        let response = self
            .api
            .post("browse", json!({ "continuation": continuation }), None)
            .await?;
        Ok(crate::innertube::parse::parse_home(&response))
    }

    pub async fn radio(&self, seed: &TrackId) -> Result<Vec<Track>, CatalogError> {
        let response = self
            .api
            .post(
                "next",
                json!({
                    "videoId": seed.0,
                    "playlistId": format!("RDAMVM{}", seed.0)
                }),
                None,
            )
            .await?;
        Ok(crate::innertube::parse::parse_radio(&response))
    }

    pub async fn lyrics_text(&self, id: &TrackId) -> Result<Option<String>, CatalogError> {
        let next = self
            .api
            .post("next", json!({ "videoId": id.0 }), None)
            .await?;
        let Some(browse_id) = crate::innertube::parse::lyrics_browse_id(&next) else {
            return Ok(None);
        };
        let lyrics = self
            .api
            .post("browse", json!({ "browseId": browse_id }), None)
            .await?;
        Ok(crate::innertube::parse::lyrics_text(&lyrics))
    }

    #[cfg(test)]
    pub(crate) fn with_base_url(
        http: reqwest::Client,
        cache_dir: PathBuf,
        base_url: String,
    ) -> Self {
        Self {
            api: Arc::new(Api::with_base_url(http, cache_dir, base_url)),
        }
    }

    #[cfg(feature = "player")]
    pub(crate) fn player_parts(
        &self,
    ) -> (Arc<crate::innertube::resolve::YouTube>, reqwest::Client) {
        (
            Arc::new(crate::innertube::resolve::YouTube::new(Arc::clone(
                &self.api,
            ))),
            self.api.http_client(),
        )
    }
}

fn search_params(kind: SearchKind) -> Option<&'static str> {
    match kind {
        SearchKind::Songs => Some("EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D"),
        SearchKind::Albums => Some("EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D"),
        SearchKind::Artists => Some("EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D"),
        SearchKind::Playlists => Some("EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D"),
        SearchKind::All => None,
    }
}
