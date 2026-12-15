//! Pins: the provider refs that pin an account, which the account screen lists and the account
//! delete guard counts. The crate does not read the settings that name them (G3); vela-server
//! supplies them.

use async_trait::async_trait;

/// One provider ref that pins an account, with the ref's display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayPin {
    pub account_key: String,
    /// The ref as the server shows it, for example `gateway:cx/gpt-6-luna@<account>`.
    pub provider_key: String,
    pub display_name: String,
}

/// Lists the pins. Without a source the hub lists none.
#[async_trait]
pub trait GatewayPinSource: Send + Sync {
    async fn pins(&self) -> Vec<GatewayPin>;
}
