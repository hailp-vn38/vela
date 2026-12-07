//! One logical model step: proactive compaction, the call, and one overflow retry.
use super::{Env, compact::compact, model_call};
use crate::run::compaction::estimate_tokens;
use crate::store::RunRecord;
use crate::{
    AgentDefinition, GatewayError, ModelMessage, ModelRequest, ModelResponse, ModelRole, ModelTool,
};
use tokio_util::sync::CancellationToken;

const STEP_LIMIT_GUIDANCE: &str = "The step limit for this task has been reached. Tools are no longer available. Reply with text only: summarize the work completed so far and list the remaining work, without calling any tool.";

pub(super) struct Spec<'a> {
    pub system: &'a str,
    pub tools: Vec<ModelTool>,
    pub capped: bool,
    /// Over 80% of the budget is used: ask the model to start wrapping up.
    pub wrap_up: bool,
}

#[allow(clippy::large_enum_variant)]
pub(super) enum Stepped {
    Done(ModelResponse, ModelRequest),
    Failed(GatewayError),
    /// Durable state could not be read; the run stays claimed and is swept again.
    Unavailable,
}

impl Spec<'_> {
    async fn request(
        &self,
        env: &Env,
        run: &RunRecord,
        agent: &AgentDefinition,
    ) -> Option<ModelRequest> {
        let tools = if self.capped {
            Vec::new()
        } else {
            self.tools.clone()
        };
        let built =
            super::build_request(&env.store, run, agent, self.system.to_owned(), tools).await;
        let mut request = match built {
            Ok(request) => request,
            Err(error) => {
                tracing::warn!(%error, "could not build model request");
                return None;
            }
        };
        if self.capped {
            request
                .messages
                .push(ModelMessage::text(ModelRole::User, STEP_LIMIT_GUIDANCE));
        } else if self.wrap_up {
            request.messages.push(ModelMessage::text(
                ModelRole::User,
                super::budget::WRAP_UP_GUIDANCE,
            ));
        }
        Some(request)
    }
}

pub(super) async fn step(
    env: &Env,
    run: &RunRecord,
    agent: &AgentDefinition,
    cancel: &CancellationToken,
    spec: &Spec<'_>,
) -> Stepped {
    let Some(mut request) = spec.request(env, run, agent).await else {
        return Stepped::Unavailable;
    };
    let limit = agent
        .context_limit_tokens
        .unwrap_or(env.runtime.context_limit_tokens);
    let percent = usize::from(env.runtime.compaction_threshold_percent);
    if estimate_tokens(&request) >= limit.saturating_mul(percent) / 100 {
        // A failed proactive compaction never fails the run: the request may still fit, and a
        // real overflow takes the retry path below.
        if let Ok(true) = compact(env, run, agent, cancel).await {
            match spec.request(env, run, agent).await {
                Some(next) => request = next,
                None => return Stepped::Unavailable,
            }
        }
    }
    let call_env = model_call::StepEnv {
        store: &env.store,
        gateway: env.gateway.as_ref(),
        emitter: &env.emitter,
        run,
        cancel,
    };
    let mut overflow_retried = false;
    loop {
        match model_call::call(&call_env, &request).await {
            Ok(response) => return Stepped::Done(response, request),
            Err(GatewayError::ContextOverflow) if !overflow_retried => {
                overflow_retried = true;
                match compact(env, run, agent, cancel).await {
                    Ok(true) => match spec.request(env, run, agent).await {
                        Some(next) => request = next,
                        None => return Stepped::Unavailable,
                    },
                    Ok(false) => return Stepped::Failed(GatewayError::ContextOverflow),
                    Err(error) => return Stepped::Failed(error),
                }
            }
            Err(error) => return Stepped::Failed(error),
        }
    }
}
