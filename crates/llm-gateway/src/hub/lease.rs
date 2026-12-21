use super::*;
use crate::leases::{GatewayLeases, NoLease};
#[cfg(any(test, feature = "test-support"))]
use crate::types::GatewayCallOutcome;

fn gateway_error(
    error: NoLease,
    binding: &GatewayBinding,
    records: &GatewayRecords,
) -> GatewayError {
    match error {
        NoLease::CoolingDown { .. } => GatewayError::AccountCoolingDown,
        NoLease::NeedsReauth => GatewayError::AccountReauthRequired,
        NoLease::Unavailable => match binding {
            GatewayBinding::Account(key) => match records.accounts.get(key) {
                None => GatewayError::AccountNotFound,
                Some(account)
                    if !account.enabled || account.status == GatewayAccountStatus::Disabled =>
                {
                    GatewayError::AccountDisabled
                }
                Some(_) => GatewayError::PoolExhausted,
            },
            GatewayBinding::Pool(_) => GatewayError::PoolExhausted,
        },
    }
}

impl LlmGatewayHub {
    pub fn leases(&self) -> std::sync::Arc<GatewayLeases> {
        self.leases.clone()
    }

    pub fn vendor_of(&self, binding: &GatewayBinding) -> Option<GatewayVendor> {
        self.leases.vendor_of(binding)
    }

    pub fn health_probe(&self, binding: &GatewayBinding) -> Result<(), GatewayError> {
        self.leases.probe(binding).map_err(|error| match error {
            NoLease::CoolingDown { .. } => GatewayError::AccountCoolingDown,
            NoLease::NeedsReauth => GatewayError::AccountReauthRequired,
            NoLease::Unavailable => gateway_error(
                error,
                binding,
                &self
                    .leases
                    .records
                    .read()
                    .unwrap_or_else(|p| p.into_inner()),
            ),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn acquire_lease(&self, binding: &GatewayBinding) -> Result<GatewayLease, GatewayError> {
        self.leases.acquire_lease(binding).map_err(|error| {
            gateway_error(
                error,
                binding,
                &self
                    .leases
                    .records
                    .read()
                    .unwrap_or_else(|p| p.into_inner()),
            )
        })
    }

    pub fn acquire_account_for_polling(
        &self,
        account_key: &str,
    ) -> Result<GatewayLease, GatewayError> {
        self.leases
            .acquire_account_for_polling(account_key)
            .map_err(|error| {
                if error == GatewayError::AccountNotFound
                    && self
                        .leases
                        .records
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .accounts
                        .get(account_key)
                        .is_some_and(|account| {
                            !account.enabled || account.status == GatewayAccountStatus::Disabled
                        })
                {
                    GatewayError::AccountDisabled
                } else {
                    error
                }
            })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn report_outcome(&self, account_key: &str, outcome: GatewayCallOutcome) {
        self.leases.report_outcome(account_key, outcome)
    }
}

#[cfg(test)]
mod health_probe_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn provider_health_pool_probe_reads_only_the_snapshot_and_does_not_advance_cursors() {
        let hub = LlmGatewayHub::new(None, Arc::new(secrets::secrets::EnvSecretResolver));
        let vendor = GatewayVendor::OpenaiCodex;
        assert_eq!(
            hub.health_probe(&GatewayBinding::Pool(vendor)),
            Err(GatewayError::PoolExhausted)
        );
        assert_eq!(
            hub.leases
                .pool_cursors
                .get(&vendor)
                .unwrap()
                .load(Ordering::Relaxed),
            0
        );
    }
}
