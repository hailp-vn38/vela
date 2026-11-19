use std::{
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::mpsc;

use crate::{
    providers::llm::{
        DurableMediaProvider, LlmCapabilityTag, LlmError, LlmEvent, LlmEventStream, LlmOperation,
        LlmOutput, LlmProvider, LlmRequest, OperationJournal, OperationState, ReferenceImage,
    },
    services::llm_gateway::{
        AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayCallErrorKind,
        GatewayLease, GatewayVendor, NoLease,
    },
};

use super::super::{
    config::LlmGatewayConfig,
    muse::{
        pool::{SharedMusePool, UpstreamFailureKind, VideoRequestSignature, job_entry},
        workflow::{
            ChatSignal, MediaBatch, MediaKind, WorkflowFailure, count_remote_user_turns,
            format_video_batches, resume_media_turn_once, run_chat_turn_once, run_media_turn_once,
        },
    },
};
use super::muse_provider::MuseProvider;

fn operation_deadline(
    op: &orchestrator_agent_rs::ToolOperation,
) -> Result<tokio::time::Instant, LlmError> {
    let seconds = u64::try_from(op.deadline_at).map_err(|_| LlmError::Timeout)?;
    let remaining = (std::time::UNIX_EPOCH + Duration::from_secs(seconds))
        .duration_since(std::time::SystemTime::now())
        .map_err(|_| LlmError::Timeout)?;
    Ok(tokio::time::Instant::now() + remaining)
}

fn classify_muse_failure(failure: WorkflowFailure, committed: bool) -> AttemptFailure {
    let detail = Some(format!("{failure:?}"));
    let kind = match failure {
        WorkflowFailure::Upstream(UpstreamFailureKind::QuotaExceeded, _) => {
            FailureKind::RateLimited {
                retry_after_secs: Some(3600),
            }
        }
        WorkflowFailure::Upstream(UpstreamFailureKind::AuthInvalid, _) => FailureKind::Unauthorized,
        // Muse historically cooled transient upstream failures for 30s. The original
        // WorkflowFailure is retained per call so the caller still receives Transient.
        WorkflowFailure::Upstream(UpstreamFailureKind::Transient, _) => FailureKind::RateLimited {
            retry_after_secs: Some(30),
        },
        WorkflowFailure::Rejected(_)
        | WorkflowFailure::Timeout(_)
        | WorkflowFailure::OutcomeUnknown(_) => FailureKind::Fatal,
    };
    AttemptFailure {
        kind,
        committed,
        detail,
    }
}

fn call_error_into_llm_error(
    error: GatewayCallError,
    workflow_failure: Option<WorkflowFailure>,
) -> LlmError {
    if let (Some(account_key), Some(detail)) = (&error.account_key, &error.detail) {
        tracing::warn!(
            event = "muse_gateway_call_failed",
            account_key,
            detail,
            "Muse workflow failed"
        );
    } else if let GatewayCallErrorKind::NoLease(kind) = error.kind {
        tracing::warn!(
            event = "muse_gateway_call_no_lease",
            kind = ?kind,
            "Muse gateway lease unavailable"
        );
    }
    workflow_failure.map_or_else(|| error.into_llm_error(), WorkflowFailure::into_llm_error)
}

impl MuseProvider {
    pub(super) fn muse_pool_for_lease(
        &self,
        _cfg: &LlmGatewayConfig,
        lease: &GatewayLease,
    ) -> Arc<SharedMusePool> {
        SharedMusePool::for_gateway_lease_with_context(
            &self.http,
            &lease.account_key,
            lease.access_token.expose(),
            self.muse_transport.clone(),
            &self.build_context(),
        )
    }

    /// Muse's agent workflow does not expose token counts, so this stream emits no `Usage` event.
    pub(super) fn spawn_muse_chat_stream(
        &self,
        effective_cfg: &LlmGatewayConfig,
        request: &LlmRequest,
    ) -> LlmEventStream {
        let timeout = effective_cfg.resolved_limits().max_total + Duration::from_secs(30);
        let req_clone = request.clone();
        let hub = Arc::clone(&self.leases);
        let http = self.http.clone();
        let binding = effective_cfg.gateway_binding.clone();
        let muse_transport = self.muse_transport.clone();
        let build_context = self.build_context();
        let last_failure = Arc::new(StdMutex::new(None));
        let (tx, mut rx) = mpsc::unbounded_channel::<Result<LlmEvent, LlmError>>();

        let join_handle =
            tokio::spawn(async move {
                let failure_slot = Arc::clone(&last_failure);
                let result = hub
                    .run(&binding, |lease| {
                        let http = http.clone();
                        let req = req_clone.clone();
                        let muse_transport = muse_transport.clone();
                        let build_context = build_context.clone();
                        let tx = tx.clone();
                        let failure_slot = Arc::clone(&failure_slot);
                        async move {
                            let pool = SharedMusePool::for_gateway_lease_with_context(
                                &http,
                                &lease.account_key,
                                lease.access_token.expose(),
                                muse_transport.clone(),
                                &build_context,
                            );
                            let emitted_delta = Arc::new(AtomicBool::new(false));
                            let emitted_flag = Arc::clone(&emitted_delta);
                            let tx_delta = tx.clone();
                            let mut activity = super::ActivityThrottle::new();
                            let res =
                                run_chat_turn_once(&pool, &req, &[], timeout, move |signal| {
                                    match signal {
                                        ChatSignal::Delta(delta) => {
                                            emitted_flag.store(true, Ordering::Relaxed);
                                            let _ = tx_delta.send(Ok(LlmEvent::TextDelta(delta)));
                                        }
                                        ChatSignal::Activity => {
                                            activity.maybe_emit(&tx_delta);
                                        }
                                    }
                                })
                                .await;

                            match res {
                                Ok(_) => Ok(()),
                                Err(failure) => {
                                    *failure_slot.lock().unwrap_or_else(|p| p.into_inner()) =
                                        Some(failure.clone());
                                    Err(classify_muse_failure(
                                        failure,
                                        emitted_delta.load(Ordering::Relaxed),
                                    ))
                                }
                            }
                        }
                    })
                    .await;

                match result {
                    Ok(_) => {
                        let _ = tx.send(Ok(LlmEvent::Finished));
                    }
                    Err(error) => {
                        let failure = last_failure
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .take();
                        let _ = tx.send(Err(call_error_into_llm_error(error, failure)));
                    }
                }
            });
        let abort_guard = tokio_util::task::AbortOnDropHandle::new(join_handle);

        let stream = futures_util::stream::poll_fn(move |cx| {
            let _keep_alive = &abort_guard;
            rx.poll_recv(cx)
        });
        Box::pin(stream)
    }

    pub(super) async fn run_muse_operation<T, F, Fut>(
        &self,
        binding: &GatewayBinding,
        pinned_account: Option<&str>,
        started_running: Arc<AtomicBool>,
        mut op: F,
    ) -> Result<T, LlmError>
    where
        F: FnMut(Arc<SharedMusePool>) -> Fut,
        Fut: std::future::Future<Output = Result<T, WorkflowFailure>>,
    {
        self.ensure_muse_vendor(binding)?;
        let last_failure = Arc::new(StdMutex::new(None));
        let failure_slot = Arc::clone(&last_failure);
        let attempt = |lease: GatewayLease| {
            let pool = self.muse_pool_for_lease(&self.config, &lease);
            let started_running = Arc::clone(&started_running);
            let failure_slot = Arc::clone(&failure_slot);
            let future = op(pool);
            async move {
                match future.await {
                    Ok(value) => Ok(value),
                    Err(failure) => {
                        *failure_slot.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some(failure.clone());
                        Err(classify_muse_failure(
                            failure,
                            started_running.load(Ordering::Relaxed),
                        ))
                    }
                }
            }
        };
        let result = match pinned_account {
            Some(account_key) => self.leases.run_pinned(account_key, attempt).await,
            None => self.leases.run(binding, attempt).await,
        };
        result.map(|result| result.value).map_err(|error| {
            let failure = last_failure
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            // A session pinned to an account must be retried later rather than cancelled when
            // that account is cooling down or briefly unavailable; only reauthentication is final.
            if pinned_account.is_some()
                && matches!(
                    error.kind,
                    GatewayCallErrorKind::NoLease(NoLease::CoolingDown | NoLease::Unavailable)
                )
            {
                return LlmError::Transient;
            }
            call_error_into_llm_error(error, failure)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn run_muse_media(
        &self,
        kind: MediaKind,
        batches: &[MediaBatch],
        images: &[ReferenceImage],
        transparent_background: bool,
        continuation_key: Option<String>,
        request_sig: Option<VideoRequestSignature>,
        existing_op: Option<&orchestrator_agent_rs::ToolOperation>,
        journal: Option<&dyn OperationJournal>,
    ) -> Result<LlmOutput, LlmError> {
        let job = continuation_key.as_deref().map(job_entry);
        // Keep a job on the account that already holds its Muse session. If that account is
        // temporarily unavailable, surface a transient error rather than falling back to the pool
        // and orphaning the remote session.
        let pinned_key = existing_op
            .and_then(|op| op.account_key.clone())
            .or_else(|| job.as_ref().and_then(|entry| entry.account_hint()));
        // A pinned session keeps its account and bypasses quota cooldown through `run_pinned`;
        // it can never move an existing Muse session to another account.
        let binding = pinned_key
            .clone()
            .map(GatewayBinding::Account)
            .unwrap_or_else(|| self.config.gateway_binding.clone());
        self.ensure_muse_vendor(&binding)?;
        // 15 minutes for the first batch plus ~13 for each further batch of a long video.
        let extra_batches = batches.len().saturating_sub(1) as u64;
        let min_timeout_ms = match kind {
            MediaKind::Video => 900_000 + 800_000 * extra_batches,
            MediaKind::Image => 180_000,
        };
        let timeout = Duration::from_millis(self.config.timeout_ms.max(min_timeout_ms));
        let deadline = match existing_op {
            Some(op) => operation_deadline(op)?,
            None => tokio::time::Instant::now() + timeout,
        };
        let started_running = Arc::new(AtomicBool::new(false));
        let started_flag = Arc::clone(&started_running);
        self.run_muse_operation(
            &binding,
            pinned_key.as_deref(),
            Arc::clone(&started_running),
            |pool| {
                let job = job.clone();
                let request_sig = request_sig.clone();
                let started_flag = Arc::clone(&started_flag);
                async move {
                    run_media_turn_once(
                        &pool,
                        kind,
                        batches,
                        images,
                        transparent_background,
                        job,
                        request_sig,
                        deadline,
                        &started_flag,
                        existing_op,
                        journal,
                    )
                    .await
                }
            },
        )
        .await
    }
}

#[async_trait::async_trait]
impl DurableMediaProvider for MuseProvider {
    async fn submit(
        &self,
        op: &LlmOperation,
        existing: Option<&orchestrator_agent_rs::ToolOperation>,
        io: &dyn OperationJournal,
    ) -> Result<LlmOutput, LlmError> {
        match op {
            LlmOperation::VideoGeneration {
                prompt,
                width,
                height,
                duration_secs,
                first_frame,
                continuation_key,
            } => {
                self.ensure_tag(LlmCapabilityTag::Video)?;
                let Some(batches) = format_video_batches(prompt, *width, *height, *duration_secs)
                else {
                    return Err(LlmError::Rejected);
                };
                let images = first_frame.clone().into_iter().collect::<Vec<_>>();
                let request_sig = Some(VideoRequestSignature {
                    prompt: prompt.clone(),
                    duration_secs: *duration_secs,
                });
                self.run_muse_media(
                    MediaKind::Video,
                    &batches,
                    &images,
                    false,
                    continuation_key.clone(),
                    request_sig,
                    existing,
                    Some(io),
                )
                .await
            }
            _ => self.execute_operation(op.clone()).await,
        }
    }

    async fn reconcile_submitting(&self, op: &orchestrator_agent_rs::ToolOperation) -> Option<u32> {
        let account_key = op.account_key.as_deref()?;
        let remote_sid = op.remote_session_id.as_deref()?;
        let lease = self.leases.pin(account_key).ok()?;
        if lease.vendor != GatewayVendor::Muse {
            return None;
        }
        let pool = self.muse_pool_for_lease(&self.config, &lease);
        let mut vm_lease = pool
            .acquire_existing_session(remote_sid.to_string())
            .await
            .ok()?;
        vm_lease.retain_session();
        let count = count_remote_user_turns(&mut vm_lease).await;
        vm_lease.finish_clean(None);
        count
    }

    async fn resume(
        &self,
        state: &OperationState,
        io: &dyn OperationJournal,
    ) -> Result<LlmOutput, LlmError> {
        self.ensure_tag(LlmCapabilityTag::Video)?;
        let Some(batches) = format_video_batches(
            &state.prompt,
            state.width,
            state.height,
            state.duration_secs,
        ) else {
            return Err(LlmError::Rejected);
        };
        let account_key = state
            .operation
            .account_key
            .clone()
            .or_else(|| {
                state
                    .continuation_key
                    .as_deref()
                    .and_then(|k| job_entry(k).account_hint())
            })
            .ok_or(LlmError::Transient)?;
        self.ensure_muse_vendor(&GatewayBinding::Account(account_key.clone()))?;
        let deadline = operation_deadline(&state.operation)?;
        let job = state.continuation_key.as_deref().map(job_entry);
        let request_sig = Some(VideoRequestSignature {
            prompt: state.prompt.clone(),
            duration_secs: state.duration_secs,
        });
        let workflow_failure = Arc::new(StdMutex::new(None));
        let failure_slot = Arc::clone(&workflow_failure);
        let result = self
            .leases
            .run_pinned(&account_key, |lease| {
                let batches = batches.clone();
                let job = job.clone();
                let request_sig = request_sig.clone();
                let failure_slot = Arc::clone(&failure_slot);
                async move {
                    if lease.vendor != GatewayVendor::Muse {
                        return Err(AttemptFailure {
                            kind: FailureKind::Rejected,
                            committed: true,
                            detail: Some("pinned account vendor changed".to_owned()),
                        });
                    }
                    let pool = self.muse_pool_for_lease(&self.config, &lease);
                    match resume_media_turn_once(
                        &pool,
                        &batches,
                        job,
                        request_sig,
                        deadline,
                        &state.operation,
                        Some(io),
                    )
                    .await
                    {
                        Ok(output) => Ok(output),
                        Err(failure) => {
                            let attempt = classify_muse_failure(failure.clone(), true);
                            *failure_slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(failure);
                            Err(attempt)
                        }
                    }
                }
            })
            .await;
        match result {
            Ok(result) => Ok(result.value),
            Err(error) => {
                let failure = workflow_failure
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take();
                let error = if let Some(failure) = failure {
                    call_error_into_llm_error(error, Some(failure))
                } else if matches!(
                    error.kind,
                    GatewayCallErrorKind::NoLease(NoLease::Unavailable | NoLease::CoolingDown)
                ) {
                    LlmError::Transient
                } else {
                    call_error_into_llm_error(error, None)
                };
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_workflow_failure_uses_cooldown_but_keeps_transient_error() {
        let failure = WorkflowFailure::Upstream(
            UpstreamFailureKind::Transient,
            "temporary Muse upstream failure".into(),
        );
        let attempt = classify_muse_failure(failure.clone(), false);

        assert_eq!(
            attempt.kind,
            FailureKind::RateLimited {
                retry_after_secs: Some(30)
            }
        );
        let error = GatewayCallError {
            kind: GatewayCallErrorKind::Attempt(attempt.kind),
            account_key: Some("muse-account".into()),
            detail: attempt.detail,
        };
        assert!(matches!(
            call_error_into_llm_error(error, Some(failure)),
            LlmError::Transient
        ));
    }
}
