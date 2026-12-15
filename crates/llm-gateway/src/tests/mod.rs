//! Tests of the gateway hub, catalog and facade. Fixtures are in `fixtures`; each scenario file
//! covers one part of the crate.

use std::{collections::BTreeMap, sync::Arc};

use secrets::credentials::CredentialCipher;
use sqlx::SqlitePool;
use url::Url;

use super::{
    AttemptFailure, FailureKind, FakeOAuthVendorDriver, GatewayAccountStatus, GatewayBinding,
    GatewayCallErrorKind, GatewayCallOutcome, GatewayError, GatewayVendor,
    ImportCookieAccountRequest, LlmGatewayHub, NoLease, OAuthCallbackSubmission, OAuthLoginMode,
    OAuthPollStatus, OAuthVendorDriver, StartOAuthLoginRequest, UpdateGatewayAccountPatch,
};

mod fixtures;

pub(crate) use fixtures::{test_hub_with_fakes, test_pool};

mod account_health;
mod account_lifecycle;
mod account_pins;
mod call_options;
mod gateway_call;
mod invariants;
mod model_gate;
mod model_ref;
mod models;
mod muse_runtime;
mod oauth;
mod quotas;
mod refresh_failures;
