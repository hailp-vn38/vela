use llm_types::LlmRequest;

use crate::{
    AttemptFailure, FailureKind, GatewayBinding, GatewayCallError, GatewayCallErrorKind, ModelRef,
    wire::{WireCtx, adapter_for, new_call_detail_sink},
};

use super::{CallOptions, Gateway, GatewayCallStream, refused_before_lease};

impl Gateway {
    /// Opens a chat stream on a model from `llm_gateway_models`. A model that is missing,
    /// disabled or unreadable is refused before any account is leased (G5). A ref with
    /// `@account` must name an account of the model's vendor.
    pub async fn open_chat(
        &self,
        model: &ModelRef,
        request: &LlmRequest,
    ) -> Result<GatewayCallStream, GatewayCallError> {
        let options = self
            .options_for(model)
            .await
            .ok_or_else(refused_before_lease)?;
        self.open_chat_on_binding(&model.binding(), request, &options)
            .await
    }

    async fn options_for(&self, model: &ModelRef) -> Option<CallOptions> {
        match self.models.get(model).await {
            Ok(Some(row)) if row.settings.enabled => Some(CallOptions::from_model(&row)),
            Ok(Some(_)) => {
                refuse_model(model, "disabled");
                None
            }
            Ok(None) => {
                refuse_model(model, "unknown");
                None
            }
            Err(_) => {
                refuse_model(model, "catalog_unavailable");
                None
            }
        }
    }

    /// Opens a chat stream on `binding` with options the caller resolved. Used by providers
    /// that still take their model from their own config; the catalog is not consulted.
    pub async fn open_chat_on_binding(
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

fn refuse_model(model: &ModelRef, reason: &'static str) {
    tracing::warn!(
        event = "llm_gateway_model_refused",
        model_ref = %model,
        reason,
        "LLM Gateway refused a model ref that the catalog does not serve"
    );
}
