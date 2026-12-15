//! Internal LLM Gateway hub managing OAuth 2.0 accounts (Anthropic, OpenAI Codex, Gemini, GitHub Copilot),
//! out-of-band proactive token renewal, and zero-SQL in-RAM lease acquisition (ADR-0130).

pub mod gateway;
pub mod hub;
pub mod leases;
pub mod oauth_flow;
pub mod types;
pub mod vendors;
pub mod wire;

mod catalog;
mod clock;
mod llm_error;
mod model_ref;
mod store;

pub use catalog::{
    GatewayModel, GatewayModelRequest, GatewayModelSettings, GatewayModelView, GatewayModels,
};
pub use gateway::{CallMode, CallOptions, Gateway, GatewayCallStream, http_client};
pub use model_ref::{ModelRef, ModelRefError};

#[cfg(test)]
mod tests;

pub use hub::{
    AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayCallOk,
    GatewayPinSource, GatewayPinnedModel, LlmGatewayHub, NoLease,
};
pub use leases::GatewayLeases;
pub use types::{
    GatewayAccountQuota, GatewayAccountStatus, GatewayAccountView,
    GatewayBinding, GatewayBoundProviderRef, GatewayCallOutcome, GatewayError, GatewayLease,
    GatewayPoolDetailView, GatewayQuotaWindow, GatewayVendor,
    GatewayVendorInfo, GatewayVendorModelPreset, ImportCookieAccountRequest,
    OAuthCallbackSubmission, OAuthLoginChallenge, OAuthLoginMode, OAuthPollStatus,
    OAuthTokenBundle, StartOAuthLoginRequest, UpdateGatewayAccountPatch,
    VendorQuotaSnapshot, valid_account_key,
};
#[cfg(any(test, feature = "test-support"))]
pub use vendors::FakeOAuthVendorDriver;
pub use vendors::{
    DeviceCodeGrant, DevicePollOutcome, ExchangedOAuthAccount, OAuthVendorDriver,
    default_vendor_drivers,
};
