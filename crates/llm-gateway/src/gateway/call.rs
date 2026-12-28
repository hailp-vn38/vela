//! The one path a facade call takes to the wire: check the binding, lease an account, check the
//! lease's vendor, then run one wire call on that account.

use std::collections::HashSet;

use async_trait::async_trait;
use llm_types::{LlmEventStream, LlmOutput, LlmRequest};

use crate::{
    AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayCallOk,
    wire::{CallDetailSink, WireAdapter, WireCtx, adapter_for, new_call_detail_sink},
};

use super::{CallOptions, Gateway, refused_before_lease};

/// One wire call on a leased account.
#[async_trait]
pub(super) trait WireOp: Sync {
    type Output: Send;

    async fn run(
        &self,
        wire: &dyn WireAdapter,
        ctx: &WireCtx<'_>,
    ) -> Result<Self::Output, AttemptFailure>;
}

pub(super) struct ChatCall<'a> {
    pub request: &'a LlmRequest,
}

#[async_trait]
impl WireOp for ChatCall<'_> {
    type Output = LlmEventStream;

    async fn run(
        &self,
        wire: &dyn WireAdapter,
        ctx: &WireCtx<'_>,
    ) -> Result<LlmEventStream, AttemptFailure> {
        wire.open_chat(ctx, self.request).await
    }
}

pub(super) struct VisionCall<'a> {
    pub prompt: &'a str,
    pub image: &'a [u8],
    pub mime: &'a str,
}

#[async_trait]
impl WireOp for VisionCall<'_> {
    type Output = LlmOutput;

    async fn run(
        &self,
        wire: &dyn WireAdapter,
        ctx: &WireCtx<'_>,
    ) -> Result<LlmOutput, AttemptFailure> {
        wire.vision(ctx, self.prompt, self.image, self.mime).await
    }
}

impl Gateway {
    /// Refuses a binding that no longer resolves to the bound vendor, leases an account on it and
    /// runs `op` through that vendor's wire. A lease of another vendor fails before its wire runs.
    pub(super) async fn run_wire_call<O: WireOp>(
        &self,
        binding: &GatewayBinding,
        opts: &CallOptions,
        strict_completion: bool,
        op: &O,
    ) -> Result<GatewayCallOk<(O::Output, CallDetailSink)>, GatewayCallError> {
        self.ensure_bound_vendor(binding, opts.bound_vendor)
            .map_err(|_| refused_before_lease())?;
        let wire = adapter_for(opts.bound_vendor);
        let mut tried = HashSet::new();
        self.leases
            .run(binding, |lease| {
                let endpoint = opts.endpoint_for(lease.vendor).to_owned();
                let detail_sink = new_call_detail_sink();
                tried.insert(lease.account_key.clone());
                let last_account = !self.leases.has_account_besides(binding, &tried);
                async move {
                    if lease.vendor != opts.bound_vendor {
                        return Err(AttemptFailure {
                            kind: FailureKind::Rejected,
                            committed: false,
                            detail: Some(
                                "leased account vendor differs from the provider's bound vendor"
                                    .to_owned(),
                            ),
                        });
                    }
                    let ctx = WireCtx {
                        http: &self.http,
                        endpoint: &endpoint,
                        lease: &lease,
                        cfg: opts,
                        detail_sink: &detail_sink,
                        strict_completion,
                        last_account,
                    };
                    op.run(wire, &ctx)
                        .await
                        .map(|value| (value, detail_sink.clone()))
                }
            })
            .await
    }
}
