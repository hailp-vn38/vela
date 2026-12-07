//! The internal gateway that plays recipes. Root agents of recipes name the provider `recipe` and
//! pin one recipe with `model_id = "<id>@<version>"`; each model step is a pure decision.
use super::set::RECIPE_PROVIDER;
use super::{RecipeDecision, RecipeSet, TaskRecipe};
use crate::{
    GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse, ModelRole, ModelUsage,
    StreamSink,
};
use serde_json::Value;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Compaction asks the agent's own provider for a summary. A recipe has no model, and it reads
/// its state from the transcript and the host's tools, so the summary is a fixed note.
const COMPACTION_NOTE: &str = "Earlier recipe steps already ran. The recipe decides its next \
step from the remaining transcript and from the host tools it calls.";

pub(crate) struct RecipeProviderRuntime {
    recipes: Arc<RecipeSet>,
}

impl RecipeProviderRuntime {
    pub(crate) fn new(recipes: Arc<RecipeSet>) -> Self {
        Self { recipes }
    }

    fn resolve(&self, model_id: &str) -> Result<&Arc<dyn TaskRecipe>, GatewayError> {
        let (id, raw_version) = model_id
            .rsplit_once('@')
            .ok_or(GatewayError::InvalidRequest)?;
        let version = raw_version
            .parse::<u32>()
            .map_err(|_| GatewayError::InvalidRequest)?;
        self.recipes
            .get(id)
            .filter(|recipe| recipe.metadata().version == version)
            .ok_or(GatewayError::HostPermanent {
                code: "RECIPE_VERSION_UNAVAILABLE",
                message: "the pinned task recipe version is unavailable",
            })
    }

    /// The first user message is the parameters, or the original request kept by compaction.
    fn request_params(request: &ModelRequest) -> Option<Value> {
        request
            .messages
            .iter()
            .filter(|message| message.role == ModelRole::User)
            .find_map(|message| {
                serde_json::from_str::<Value>(&message.text)
                    .ok()
                    .or_else(|| {
                        let original = message.text.split_once("<original_request>")?.1;
                        let original = original.split_once("</original_request>")?.0.trim();
                        serde_json::from_str::<Value>(original).ok()
                    })
            })
    }
}

#[async_trait::async_trait]
impl ModelGateway for RecipeProviderRuntime {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new(
            RECIPE_PROVIDER,
            "task-recipe-runtime:v1",
        )]
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        cancel: &CancellationToken,
        _sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        if cancel.is_cancelled() {
            return Err(GatewayError::Cancelled);
        }
        let reply = |text: String, tool_calls: Vec<_>| ModelResponse {
            finish_reason: if tool_calls.is_empty() {
                "stop"
            } else {
                "tool_calls"
            }
            .into(),
            text,
            tool_calls,
            usage: Some(ModelUsage::new(0, 0)),
        };
        if request.system == crate::run::SUMMARY_SYSTEM {
            return Ok(reply(COMPACTION_NOTE.to_owned(), Vec::new()));
        }
        let recipe = self.resolve(&request.model_id)?;
        let params = Self::request_params(request).ok_or(GatewayError::InvalidRequest)?;
        match recipe.next(&params, &request.messages) {
            RecipeDecision::ToolCalls(calls) => Ok(reply(String::new(), calls)),
            RecipeDecision::Complete(summary) => Ok(reply(summary, Vec::new())),
            RecipeDecision::Failed {
                stop_reason,
                failed_step,
            } => {
                tracing::error!(%stop_reason, failed_step, "recipe step failed");
                Err(GatewayError::HostPermanent {
                    code: "RECIPE_STEP_FAILED",
                    message: "a deterministic task recipe step failed",
                })
            }
        }
    }
}
