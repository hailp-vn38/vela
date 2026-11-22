//! Admin HTTP endpoints for the Inference API (`/api/admin/inference-api/*`).

mod aliases;
mod keys;
mod models;

pub(super) use aliases::{delete_alias, set_alias};
pub(super) use keys::{create_key, list_keys, patch_key, revoke_key};
pub(super) use models::list_models;
