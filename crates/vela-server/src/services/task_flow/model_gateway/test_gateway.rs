//! Test gateway over an OpenAI-compatible mock server, for tests that need real HTTP turns.

use std::sync::Arc;

use super::{ServerModelGateway, tests::provider};
use crate::providers::ProviderBuildContext;

/// A [`ServerModelGateway`] serving `provider_ref` from `base_url`.
pub(crate) fn mock_gateway(provider_ref: &str, base_url: &str) -> Arc<ServerModelGateway> {
    let mut entry = provider(base_url.to_owned());
    entry.provider_ref = provider_ref.to_owned();
    Arc::new(ServerModelGateway::new(
        &[entry],
        &ProviderBuildContext::isolated(),
        None,
        None,
    ))
}
