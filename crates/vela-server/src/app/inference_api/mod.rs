//! OpenAI-compatible HTTP surface mounted at `/v1` when `api.inference_api_enabled` is on.

mod auth;
mod error;
mod models;
mod router;
#[cfg(test)]
mod tests;

pub(super) use router::router;
