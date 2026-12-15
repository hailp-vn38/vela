//! `llm_gateway_models`: the models the gateway serves. Each row is keyed by its model ref
//! without `@account`, so a ref that pins an account uses the same row as the pool ref.

mod model;
mod models;
mod validate;
mod view;

pub use model::{GatewayModel, GatewayModelSettings};
pub use models::GatewayModels;
pub use view::{GatewayModelRequest, GatewayModelView};
