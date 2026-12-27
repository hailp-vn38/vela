//! Bounded, separately authenticated Admin HTTP surface.

mod agents;
pub(crate) mod auth;
mod background;
mod common;
mod crawl;
mod deletion;
mod devices;
mod firmware;
mod history;
mod inference_api;
pub(super) mod knowledge;
mod llm_gateway;
mod mcp;
mod middleware;
mod models;
pub(super) mod news;
mod notifications;
mod provider_defaults;
mod providers;
mod router;
mod speakers;
mod system;
mod system_settings;
mod templates;

pub(super) use router::router;

use super::AppState;
use crate::{database::external_mcp_policy, patch::Patch, providers::provider_config};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use common::{
    MAX_ASR_TEST_BODY, MAX_BODY, MAX_JOB_CREATE_BODY, MAX_QUICK_CAPTURE_BODY,
    MAX_SPEAKER_SAMPLE_BODY, PAGE_MAX, PageQuery, database, error, expected, json, json_with_limit,
    now, page_bounds, security, sql_error, valid_identity, valid_key, valid_metadata, valid_text,
    write_error,
};
use middleware::{authenticate, transport};
pub(crate) use middleware::{id, request_id};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;
