//! Internal LLM Gateway hub managing OAuth 2.0 accounts (Anthropic, OpenAI Codex, Gemini, GitHub Copilot),
//! out-of-band proactive token renewal, and zero-SQL in-RAM lease acquisition (ADR-0130).

pub mod hub;
pub mod leases;
pub mod oauth_flow;
pub mod types;
pub mod vendors;

#[cfg(test)]
mod tests;

pub(crate) use hub::persist_global_muse_runtime_credential;
pub use hub::{
    AttemptFailure, FailureKind, GatewayCallError, GatewayCallErrorKind, GatewayCallOk,
    LlmGatewayHub, NoLease, SharedGatewayHub, global_gateway_leases,
};
pub use leases::GatewayLeases;
pub use types::{
    CreatePoolModelRequest, GatewayAccountQuota, GatewayAccountStatus, GatewayAccountView,
    GatewayBinding, GatewayBoundProviderRef, GatewayCallOutcome, GatewayError, GatewayLease,
    GatewayPoolDetailView, GatewayPoolModelView, GatewayQuotaWindow, GatewayVendor,
    GatewayVendorInfo, GatewayVendorModelPreset, ImportCookieAccountRequest,
    OAuthCallbackSubmission, OAuthLoginChallenge, OAuthLoginMode, OAuthPollStatus,
    OAuthTokenBundle, StartOAuthLoginRequest, UpdateGatewayAccountPatch, UpdatePoolModelPatch,
    VendorQuotaSnapshot, valid_account_key,
};
pub use vendors::{
    DeviceCodeGrant, DevicePollOutcome, ExchangedOAuthAccount, FakeOAuthVendorDriver,
    OAuthVendorDriver, default_vendor_drivers,
};
