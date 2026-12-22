use crate::{database::DesiredProvider, providers::gateway_model::GATEWAY_MODEL_ADAPTER};

/// Exact desired version. Database ids are AUTOINCREMENT and never accepted in Admin input.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProviderIdentity {
    Database(i64),
    Draft(uuid::Uuid),
    /// A `llm_gateway_models` row, served under its `gateway:<model ref>` key.
    Gateway(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProviderVersion {
    pub identity: ProviderIdentity,
    pub revision: i64,
}

impl ProviderVersion {
    /// The version a stored snapshot names. Rows of `providers` and of `llm_gateway_models` have
    /// separate id spaces, so the origin decides the identity and callers never choose it.
    pub fn of(snapshot: &DesiredProvider) -> Self {
        if snapshot.adapter == GATEWAY_MODEL_ADAPTER {
            Self::gateway(snapshot.key.clone(), snapshot.revision)
        } else {
            Self::database(snapshot.id, snapshot.revision)
        }
    }

    pub fn database(id: i64, revision: i64) -> Self {
        Self {
            identity: ProviderIdentity::Database(id),
            revision,
        }
    }

    pub fn gateway(key: String, revision: i64) -> Self {
        Self {
            identity: ProviderIdentity::Gateway(key),
            revision,
        }
    }
}

/// Opaque hash of an adapter-owned typed resource specification and verified artifact identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceKey(pub [u8; 32]);

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
