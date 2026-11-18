use std::{collections::HashSet, future::Future};

use crate::providers::llm::LlmError;

use super::LlmGatewayHub;
use crate::services::llm_gateway::types::{GatewayBinding, GatewayCallOutcome, GatewayLease};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    RateLimited { retry_after_secs: Option<u64> },
    Unauthorized,
    Transient,
    Rejected,
    Fatal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptFailure {
    pub kind: FailureKind,
    pub committed: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLease {
    CoolingDown,
    NeedsReauth,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayCallErrorKind {
    NoLease(NoLease),
    Attempt(FailureKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallError {
    pub kind: GatewayCallErrorKind,
    pub account_key: Option<String>,
    pub detail: Option<String>,
}

impl GatewayCallError {
    pub fn into_llm_error(self) -> LlmError {
        match self.kind {
            GatewayCallErrorKind::NoLease(NoLease::CoolingDown) => LlmError::RateLimited {
                retry_after_secs: None,
            },
            GatewayCallErrorKind::NoLease(NoLease::NeedsReauth)
            | GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => LlmError::Unauthorized,
            GatewayCallErrorKind::NoLease(NoLease::Unavailable)
            | GatewayCallErrorKind::Attempt(FailureKind::Rejected) => LlmError::Rejected,
            GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
                LlmError::RateLimited { retry_after_secs }
            }
            GatewayCallErrorKind::Attempt(FailureKind::Transient) => LlmError::Transient,
            GatewayCallErrorKind::Attempt(FailureKind::Fatal) => LlmError::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayCallOk<T> {
    pub value: T,
    pub account_key: String,
}

impl LlmGatewayHub {
    pub async fn run<T, F, Fut>(
        &self,
        binding: &GatewayBinding,
        mut attempt: F,
    ) -> Result<GatewayCallOk<T>, GatewayCallError>
    where
        F: FnMut(GatewayLease) -> Fut,
        Fut: Future<Output = Result<T, AttemptFailure>>,
    {
        let pool = matches!(binding, GatewayBinding::Pool(_));
        let max_attempts = if pool {
            crate::providers::llm::gateway::MAX_POOL_FAILOVER_ATTEMPTS
        } else {
            1
        };
        let mut excluded = HashSet::new();
        let mut lease = self
            .acquire_lease(binding)
            .map_err(|err| GatewayCallError {
                kind: GatewayCallErrorKind::NoLease(match err {
                    super::super::types::GatewayError::AccountCoolingDown => NoLease::CoolingDown,
                    super::super::types::GatewayError::AccountReauthRequired => {
                        NoLease::NeedsReauth
                    }
                    _ => NoLease::Unavailable,
                }),
                account_key: None,
                detail: None,
            })?;

        for attempt_index in 0..max_attempts {
            let account_key = lease.account_key.clone();
            let rejected_token = lease.access_token.expose().to_owned();
            excluded.insert(account_key.clone());
            let mut result = attempt(lease.clone()).await;
            if let Err(failure) = &result
                && failure.kind == FailureKind::Unauthorized
                && !failure.committed
                && let Some(refreshed_lease) = self
                    .try_refresh_on_unauthorized(&account_key, &rejected_token)
                    .await
            {
                result = attempt(refreshed_lease.clone()).await;
                lease = refreshed_lease;
            }

            match result {
                Ok(value) => {
                    self.report_outcome(&lease.account_key, GatewayCallOutcome::Success);
                    return Ok(GatewayCallOk {
                        value,
                        account_key: lease.account_key,
                    });
                }
                Err(failure) => {
                    if !failure.committed {
                        match failure.kind {
                            FailureKind::RateLimited { retry_after_secs } => self.report_outcome(
                                &account_key,
                                GatewayCallOutcome::RateLimited { retry_after_secs },
                            ),
                            FailureKind::Unauthorized => {
                                self.report_outcome(&account_key, GatewayCallOutcome::Unauthorized)
                            }
                            FailureKind::Transient | FailureKind::Rejected | FailureKind::Fatal => {
                            }
                        }
                    }

                    let should_fail_over = pool
                        && attempt_index + 1 < max_attempts
                        && !failure.committed
                        && matches!(
                            failure.kind,
                            FailureKind::RateLimited { .. }
                                | FailureKind::Unauthorized
                                | FailureKind::Transient
                                | FailureKind::Rejected
                        );
                    if should_fail_over
                        && let Ok(next_lease) = self.acquire_lease_excluding(binding, &excluded)
                    {
                        lease = next_lease;
                        continue;
                    }

                    return Err(GatewayCallError {
                        kind: GatewayCallErrorKind::Attempt(failure.kind),
                        account_key: Some(account_key),
                        detail: failure.detail,
                    });
                }
            }
        }

        unreachable!("one lease is acquired for every configured Gateway Attempt")
    }
}
