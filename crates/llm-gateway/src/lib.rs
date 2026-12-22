//! Internal LLM Gateway hub managing OAuth 2.0 accounts (Anthropic, OpenAI Codex, Gemini, GitHub Copilot),
//! out-of-band proactive token renewal, and zero-SQL in-RAM lease acquisition (ADR-0130).

pub mod gateway;
pub mod hub;
pub mod oauth_flow;
pub mod types;
pub mod vendors;

mod catalog;
mod clock;
mod leases;
mod llm_error;
mod model_ref;
mod store;
pub(crate) mod wire;

/// The account snapshot a test seam swaps in. Production code never names it.
#[cfg(any(test, feature = "test-support"))]
pub use leases::GatewayRecords;

pub use catalog::{
    GatewayModel, GatewayModelRequest, GatewayModelSettings, GatewayModelView, GatewayModels,
};
pub use gateway::{CallMode, Gateway, GatewayCallStream};
pub use model_ref::{ModelRef, ModelRefError};
pub use wire::drain_next_sse_line;

#[cfg(test)]
mod tests;

pub use hub::{
    AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayCallOk, GatewayPin,
    GatewayPinSource, LlmGatewayHub, NoLease,
};
pub use leases::GatewayLeases;
pub use types::{
    GatewayAccountQuota, GatewayAccountStatus, GatewayAccountView, GatewayBinding,
    GatewayBoundProviderRef, GatewayCallOutcome, GatewayError, GatewayLease, GatewayPoolDetailView,
    GatewayQuotaWindow, GatewayVendor, GatewayVendorInfo, GatewayVendorModelPreset,
    OAuthCallbackSubmission, OAuthLoginChallenge, OAuthLoginMode, OAuthPollStatus,
    OAuthTokenBundle, StartOAuthLoginRequest, UpdateGatewayAccountPatch, VendorQuotaSnapshot,
    valid_account_key,
};
#[cfg(any(test, feature = "test-support"))]
pub use vendors::FakeOAuthVendorDriver;
pub use vendors::{
    DeviceCodeGrant, DevicePollOutcome, ExchangedOAuthAccount, GatewayUpstreamModel,
    OAuthVendorDriver, default_vendor_drivers,
};
