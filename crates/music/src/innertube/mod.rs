mod api;
mod credentials;
pub(crate) mod parse;

pub(crate) use api::Api;

#[cfg(feature = "player")]
pub(super) mod resolve;

const MUSIC_URL: &str = "https://music.youtube.com";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
