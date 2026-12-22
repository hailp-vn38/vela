//! Server-owned model gateway for orchestrator agent turns.
mod collect;
pub(super) mod convert;
pub(super) mod details;
mod direct;
pub(super) mod gateway;
mod observe;
mod route;
mod thinking;

#[cfg(test)]
pub(crate) mod test_gateway;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

use orchestrator::{
    GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, StreamSink,
};
use tokio_util::sync::CancellationToken;

use crate::{
    providers::{ProviderBuildContext, llm::metered::LlmOutcomeObserver},
    services::llm_usage::LlmUsageLedger,
};

use super::agent_settings::ResolvedLlmProvider;
use details::PendingCallDetails;
use observe::{CallFailure, Observers};
use route::Route;

/// A chat-capable catalog entry, as reported by the last `reload`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChatModel {
    pub(crate) provider_ref: String,
    pub(crate) name: String,
    pub(crate) model: String,
}

pub(crate) struct ServerModelGateway {
    routes: RwLock<BTreeMap<String, (ModelProvider, Arc<Route>)>>,
    chat_models: RwLock<Vec<ChatModel>>,
    build_context: ProviderBuildContext,
    http: reqwest::Client,
    observers: Observers,
    details: PendingCallDetails,
}

impl ServerModelGateway {
    pub(crate) fn new(
        catalog: &[ResolvedLlmProvider],
        build_context: &ProviderBuildContext,
        usage: Option<Arc<LlmUsageLedger>>,
        health: Option<Arc<dyn LlmOutcomeObserver>>,
    ) -> Self {
        let gateway = Self {
            routes: RwLock::new(BTreeMap::new()),
            chat_models: RwLock::new(Vec::new()),
            build_context: build_context.clone(),
            http: reqwest::Client::new(),
            observers: Observers { usage, health },
            details: PendingCallDetails::default(),
        };
        gateway.reload(catalog);
        gateway
    }

    pub(crate) fn reload(&self, catalog: &[ResolvedLlmProvider]) {
        let routes = catalog
            .iter()
            .map(|entry| {
                let (provider, route) = Route::from_catalog(entry, &self.build_context);
                (provider.id.clone(), (provider, Arc::new(route)))
            })
            .collect();
        *self
            .routes
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = routes;
        *self
            .chat_models
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = catalog
            .iter()
            .filter(|entry| {
                entry.is_configured()
                    && entry.supports_tag("chat")
                    && !entry.model.trim().is_empty()
            })
            .map(|entry| ChatModel {
                provider_ref: entry.provider_ref.clone(),
                name: entry.name.clone(),
                model: entry.model.clone(),
            })
            .collect();
    }

    /// Chat-capable providers from the database and the LLM Gateway, with their default model.
    pub(crate) fn chat_models(&self) -> Vec<ChatModel> {
        self.chat_models
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[async_trait::async_trait]
impl ModelGateway for ServerModelGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        self.routes
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .map(|(provider, _)| provider.clone())
            .collect()
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let provider = request.provider_id.trim();
        let model = request.model_id.trim();
        self.details.begin_call(provider);
        if model.is_empty() {
            return Err(GatewayError::NotConfigured);
        }
        let route = self
            .routes
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(provider)
            .map(|(_, route)| Arc::clone(route))
            .ok_or(GatewayError::NotConfigured)?;

        let work = async {
            let first_byte = tokio::time::Instant::now() + request.limits.first_byte;
            let stream = tokio::time::timeout_at(first_byte, route.open(&self.http, request))
                .await
                .map_err(|_| CallFailure::timeout(GatewayError::Stalled))??;
            collect::collect(stream, request, first_byte, sink).await
        };
        let result = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(GatewayError::Cancelled),
            result = tokio::time::timeout(request.limits.max_total, work) => {
                result.unwrap_or_else(|_| Err(CallFailure::timeout(GatewayError::RequestLimitExceeded)))
            }
        };
        if cancel.is_cancelled() {
            return Err(GatewayError::Cancelled);
        }
        match result {
            Ok((response, reported)) => {
                // The response can use an estimate for budgeting. The ledger tracks only
                // measured tokens and counts the requests with missing usage.
                self.observers.success(provider, model, reported);
                Ok(response)
            }
            Err(failure) => {
                self.observers.failure(provider, model, &failure);
                self.details.store_for_current_task(
                    provider,
                    failure
                        .detail
                        .unwrap_or_else(|| failure.error.message().to_owned()),
                );
                Err(failure.error)
            }
        }
    }

    fn take_last_error_detail(&self, provider_id: &str) -> Option<String> {
        self.details.take_for_current_task(provider_id.trim())
    }
}
