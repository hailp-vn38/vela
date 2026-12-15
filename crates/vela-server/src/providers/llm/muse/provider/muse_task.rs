use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

use crate::providers::llm::muse::{pool::job_entry, workflow::agent_task};
use super::muse_provider::MuseProvider;
use crate::providers::llm::{
    AgentTaskError, AgentTaskProvider, AgentTurnOutput, AgentTurnRequest, OperationJournal,
};
use llm_gateway::{
    AttemptFailure, FailureKind, GatewayCallErrorKind, GatewayLease, GatewayVendor, NoLease,
};

static SLOTS: LazyLock<Mutex<HashMap<String, Arc<Semaphore>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn map_gateway_error(error: NoLease) -> AgentTaskError {
    match error {
        NoLease::NeedsReauth => AgentTaskError::NeedsReauth,
        NoLease::CoolingDown => AgentTaskError::RetryLater("Muse account is cooling down".into()),
        NoLease::Unavailable => AgentTaskError::Rejected("Muse account unavailable".into()),
    }
}

fn attempt_failure(error: &AgentTaskError) -> AttemptFailure {
    AttemptFailure {
        kind: if matches!(error, AgentTaskError::NeedsReauth) {
            FailureKind::Unauthorized
        } else {
            FailureKind::Fatal
        },
        // A task operation may already have durable journal state. Never refresh or fail over it.
        committed: true,
        detail: Some(error.to_string()),
    }
}

fn map_gateway_call_error(error: GatewayCallErrorKind) -> AgentTaskError {
    match error {
        GatewayCallErrorKind::NoLease(error) => map_gateway_error(error),
        GatewayCallErrorKind::Attempt(FailureKind::Unauthorized) => AgentTaskError::NeedsReauth,
        GatewayCallErrorKind::Attempt(FailureKind::RateLimited { retry_after_secs }) => {
            AgentTaskError::RetryLater(format!(
                "Muse gateway is rate limited ({retry_after_secs:?})"
            ))
        }
        GatewayCallErrorKind::Attempt(FailureKind::Transient) => {
            AgentTaskError::RetryLater("Muse gateway request failed transiently".into())
        }
        GatewayCallErrorKind::Attempt(FailureKind::Rejected | FailureKind::Fatal) => {
            AgentTaskError::Rejected("Muse gateway request failed".into())
        }
        GatewayCallErrorKind::Refused => {
            AgentTaskError::Rejected("Muse gateway does not serve the model".into())
        }
    }
}

#[async_trait::async_trait]
impl AgentTaskProvider for MuseProvider {
    async fn run_turn(
        &self,
        request: &AgentTurnRequest,
        journal: &dyn OperationJournal,
        progress: &(dyn for<'a> Fn(&'a str) + Send + Sync),
    ) -> Result<AgentTurnOutput, AgentTaskError> {
        let job = job_entry(&request.session_key);
        let pinned = request
            .operation
            .account_key
            .clone()
            .or_else(|| job.account_hint());
        if let Some(key) = pinned.as_ref() {
            self.ensure_muse_vendor(&llm_gateway::GatewayBinding::Account(
                key.clone(),
            ))
            .map_err(|_| AgentTaskError::Rejected("Muse account vendor changed".into()))?;
        } else {
            self.ensure_muse_vendor(&self.config.binding)
                .map_err(|_| AgentTaskError::Rejected("Muse account vendor changed".into()))?;
        }
        let task_error = Arc::new(Mutex::new(None));
        let task_error_slot = Arc::clone(&task_error);
        let attempt = |lease: GatewayLease| {
            let task_error_slot = Arc::clone(&task_error_slot);
            let job = job.clone();
            async move {
                let result = if lease.vendor != GatewayVendor::Muse {
                    Err(AgentTaskError::Rejected("provider is not Muse".into()))
                } else {
                    let semaphore = {
                        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
                        Arc::clone(
                            slots
                                .entry(lease.account_key.clone())
                                .or_insert_with(|| Arc::new(Semaphore::new(2))),
                        )
                    };
                    match tokio::time::timeout(Duration::from_secs(60), semaphore.acquire_owned())
                        .await
                    {
                        Err(_) => Err(AgentTaskError::RetryLater(
                            "Muse account task slots occupied".into(),
                        )),
                        Ok(Err(_)) => Err(AgentTaskError::Rejected("task slots closed".into())),
                        Ok(Ok(_permit)) => {
                            let pool = self.muse_pool_for_lease(&self.config, &lease);
                            agent_task::run_turn(&pool, job, request, journal, progress).await
                        }
                    }
                };
                match result {
                    Ok(output) => Ok(output),
                    Err(error) => {
                        let failure = attempt_failure(&error);
                        *task_error_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(error);
                        Err(failure)
                    }
                }
            }
        };
        let result = if let Some(key) = pinned {
            self.leases.run_pinned(&key, attempt).await
        } else {
            self.leases.run(&self.config.binding, attempt).await
        };
        match result {
            Ok(result) => Ok(result.value),
            Err(error) => {
                if let Some(task_error) =
                    task_error.lock().unwrap_or_else(|e| e.into_inner()).take()
                {
                    Err(task_error)
                } else {
                    Err(map_gateway_call_error(error.kind))
                }
            }
        }
    }
}
