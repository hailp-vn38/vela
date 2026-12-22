mod album;
mod artist;
mod charts;
mod common;
mod home;
mod lyrics;
mod playlist;
mod radio;
mod search;

pub(crate) use album::parse as parse_album;
pub(crate) use artist::parse as parse_artist;
pub(crate) use charts::parse as parse_charts;
pub(crate) use home::parse as parse_home;
pub(crate) use lyrics::{browse_id as lyrics_browse_id, text as lyrics_text};
pub(crate) use playlist::parse as parse_playlist;
pub(crate) use radio::parse as parse_radio;
pub(crate) use search::parse as parse_search;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
