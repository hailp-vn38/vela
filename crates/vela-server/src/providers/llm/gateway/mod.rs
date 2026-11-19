pub mod config;
pub mod descriptor;
pub(crate) mod muse;
pub mod provider;
mod wire;
mod wire_anthropic;
mod wire_codex;
mod wire_gemini;
mod wire_openai;

pub(crate) const MAX_POOL_FAILOVER_ATTEMPTS: usize = 4;

#[cfg(test)]
mod tests;

pub use config::{
    CustomLimits, LlmGatewayConfig, TIMEOUT_PROFILES, TimeoutProfile,
    delegates_credentials_to_gateway, resolve, valid_timeout_bounds,
};
pub use provider::{
    GatewayHttpProvider, GatewayProvider, LateBoundGatewayProvider, LlmGatewayProvider,
    MuseProvider,
};
