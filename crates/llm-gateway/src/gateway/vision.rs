use llm_types::LlmOutput;

use crate::{
    AttemptFailure, FailureKind, GatewayBinding, GatewayCallError,
    wire::{WireCtx, adapter_for, new_call_detail_sink},
};

use super::{CallOptions, Gateway, refused_before_lease};

impl Gateway {
    /// Runs one vision call on `binding`, failing over between the accounts it resolves to.
    pub async fn vision(
        &self,
        binding: &GatewayBinding,
        prompt: &str,
        image: &[u8],
        mime: &str,
        opts: &CallOptions,
    ) -> Result<LlmOutput, GatewayCallError> {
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
                        strict_completion: false,
                    };
                    wire.vision(&ctx, prompt, image, mime)
                        .await
                        .map(|output| (output, detail_sink.clone()))
                }
            })
            .await
            .map(|outcome| outcome.value.0)
    }
}
