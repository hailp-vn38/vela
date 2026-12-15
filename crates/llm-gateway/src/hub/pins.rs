//! Pinned refs: the `gateway:<model ref>@<account>` refs that stored settings name. The account
//! screen lists them. The crate does not read those settings (G3); vela-server supplies them.

use async_trait::async_trait;

use crate::ModelRef;

/// A model ref that a stored setting pins to an account, with the model's display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayPinnedModel {
    pub model_ref: ModelRef,
    pub display_name: String,
}

/// Lists the pinned refs. Without a source the hub lists no pins.
#[async_trait]
pub trait GatewayPinSource: Send + Sync {
    async fn pinned_models(&self) -> Vec<GatewayPinnedModel>;
}
