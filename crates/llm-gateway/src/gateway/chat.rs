use llm_types::LlmRequest;

use crate::{
    AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayCallErrorKind,
    wire::{WireCtx, adapter_for, new_call_detail_sink},
};

use super::{CallOptions, Gateway, GatewayCallStream, refused_before_lease};

impl Gateway {
    /// Opens a chat stream on `binding`, failing over between the accounts it resolves to.
    pub async fn open_chat(
        &self,
        binding: &GatewayBinding,
        request: &LlmRequest,
        opts: &CallOptions,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        self.ensure_bound_vendor(binding, opts.bound_vendor)
            .map_err(|_| refused_before_lease())?;
        let wire = adapter_for(opts.bound_vendor).ok_or_else(refused_before_lease)?;
        self.leases
            .run(binding, |lease| {
                let endpoint = opts.endpoint_for(lease.vendor).to_owned();
                let detail_sink = new_call_detail_sink();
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
                        strict_completion: opts.strict_completion,
                    };
                    wire.open_chat(&ctx, request)
                        .await
                        .map(|stream| (stream, detail_sink.clone()))
                }
            })
            .await
            .map(|outcome| GatewayCallStream {
                events: outcome.value.0,
                account_key: Some(outcome.account_key),
                detail_sink: outcome.value.1,
            })
            .map_err(|mut error| {
                if let GatewayCallErrorKind::NoLease(kind) = error.kind {
                    error.detail = Some(format!(
                        "no active OAuth account lease available for gateway binding '{}' ({kind:?})",
                        binding.as_config_string()
                    ));
                }
                error
            })
    }
}
