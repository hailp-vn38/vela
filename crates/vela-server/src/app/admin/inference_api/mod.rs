//! Admin HTTP endpoints for the Inference API (`/api/admin/inference-api/*`).

mod keys;

pub(super) use keys::{create_key, list_keys, patch_key, revoke_key};
