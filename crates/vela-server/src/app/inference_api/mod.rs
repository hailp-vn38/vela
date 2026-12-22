//! Client-compatible HTTP surface mounted at `/v1` when `api.inference_api_enabled` is on.

mod auth;
mod chat;
mod error;
mod models;
mod respond;
mod responses;
mod router;
mod speech;
mod speech_encoder;
#[cfg(test)]
mod tests;
mod translate;

pub(super) use router::router;
