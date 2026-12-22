use std::{future::Future, pin::Pin, time::Duration};

use reqwest::StatusCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    File,
    Hls,
}

#[derive(Debug)]
pub(crate) enum ResolveError {
    NeedsAccount,
    NotPlayable,
    Refused { status: String, reason: String },
    Api(String),
    Http(StatusCode),
    InvalidResponse(String),
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsAccount => formatter.write_str("stream requires an account"),
            Self::NotPlayable => formatter.write_str("track has no supported audio stream"),
            Self::Refused { status, reason } => {
                write!(formatter, "player refused the stream ({status}): {reason}")
            }
            Self::Api(message) => formatter.write_str(message),
            Self::Http(status) => write!(formatter, "player returned HTTP {status}"),
            Self::InvalidResponse(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ResolveError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Codec {
    Opus,
    Aac,
}

#[derive(Debug)]
pub(crate) enum Media {
    File {
        url: String,
        size: Option<u64>,
    },
    Segments {
        starts: Vec<Duration>,
        urls: Vec<String>,
    },
}

#[derive(Debug)]
pub(crate) struct Resolved {
    pub(crate) media: Media,
    pub(crate) duration: Option<Duration>,
    pub(crate) loudness_db: Option<f32>,
    pub(crate) codec: Codec,
    pub(crate) user_agent: String,
}

pub(crate) type ResolveFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Resolved, ResolveError>> + Send + 'a>>;

pub(crate) trait Resolver: Send + Sync {
    fn resolve(&self, id: &str, mode: Mode) -> ResolveFuture<'_>;
}
