//! A gateway hub over an in-memory database with the fake OAuth drivers, for the provider tests.

use std::{collections::BTreeMap, sync::Arc};

use crate::database::{Database, credentials::CredentialCipher};
use ::llm_gateway::{FakeOAuthVendorDriver, GatewayVendor, LlmGatewayHub, OAuthVendorDriver};

pub(crate) async fn create_test_hub() -> Arc<LlmGatewayHub> {
    create_test_hub_with_pool().await.0
}

/// The hub and the pool it reads the model catalog from.
pub(crate) async fn create_test_hub_with_pool() -> (Arc<LlmGatewayHub>, sqlx::SqlitePool) {
    let db = Database::connect(&crate::config::DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("sqlite memory");
    let pool = db.pool().clone();
    let cipher = Arc::new(CredentialCipher::new(1, &[0x42; 32]).expect("cipher"));
    let mut drivers: BTreeMap<GatewayVendor, Arc<dyn OAuthVendorDriver>> = BTreeMap::new();
    for vendor in GatewayVendor::ALL {
        drivers.insert(vendor, Arc::new(FakeOAuthVendorDriver::new(vendor)));
    }
    (
        Arc::new(LlmGatewayHub::with_drivers(
            Some(pool.clone()),
            cipher,
            drivers,
        )),
        pool,
    )
}
