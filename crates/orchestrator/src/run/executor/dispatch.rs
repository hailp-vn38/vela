//! Execute host tools with bounded cancellation, outcome verification and durable side effects.
use super::{Settled, ToolLimits};
use crate::artifact::{ArtifactStore, CODE_ARTIFACT_INVALID_INPUT};
use crate::store::SessionStore;
use crate::{HostTool, ToolContext, ToolEffect, ToolError, ToolOutcome};
use futures_util::FutureExt;
use std::{panic::AssertUnwindSafe, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub(crate) enum Dispatch {
    Settled(Settled),
    Cancelled,
    Unknown(&'static str),
    RetryLater(String),
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_host(
    tool: Arc<dyn HostTool>,
    context: ToolContext,
    args: serde_json::Value,
    limits: ToolLimits,
    store: &SessionStore,
    artifacts: &ArtifactStore,
    cancel: &CancellationToken,
    shutdown: &CancellationToken,
) -> Dispatch {
    let effect = tool.descriptor().effect;
    let scope = context.scope().clone();
    let limit = tool.timeout().unwrap_or(limits.timeout);
    let guarded = AssertUnwindSafe(tool.execute(context, args)).catch_unwind();
    let watch = async {
        cancel.cancelled().await;
        let grace = if shutdown.is_cancelled() {
            limits
                .shutdown_grace
                .saturating_sub(Duration::from_secs(5))
                .max(limits.shutdown_grace / 2)
                .min(Duration::from_secs(20))
        } else {
            Duration::from_secs(30)
        };
        tokio::time::sleep(grace).await;
    };
    let result = tokio::time::timeout(limit, async {
        tokio::select! { result = guarded => Some(result), () = watch => None }
    })
    .await;
    match result {
        Ok(Some(Ok(Ok(outcome)))) => {
            let result = verify_artifacts(artifacts, &scope, &outcome)
                .await
                .map(|()| outcome);
            Dispatch::Settled(limits.settle(result))
        }
        Ok(Some(Ok(Err(err)))) => {
            if effect == ToolEffect::Resumable && shutdown.is_cancelled() && err.code == "CANCELLED"
            {
                Dispatch::Cancelled
            } else if effect == ToolEffect::Resumable && err.code == "TOOL_OUTCOME_UNKNOWN" {
                Dispatch::Unknown("TOOL_OUTCOME_UNKNOWN")
            } else if effect == ToolEffect::Resumable
                && err.code == crate::tool::CODE_TOOL_RETRY_LATER
            {
                Dispatch::RetryLater(err.message)
            } else {
                Dispatch::Settled(limits.settle(Err(err)))
            }
        }
        Ok(None) => Dispatch::Cancelled,
        Err(_) => {
            abnormal(
                effect,
                &scope,
                store,
                &limits,
                "TOOL_TIMEOUT",
                "the tool exceeded its time limit",
            )
            .await
        }
        Ok(Some(Err(_))) => {
            abnormal(
                effect,
                &scope,
                store,
                &limits,
                "TOOL_PANICKED",
                "the tool panicked",
            )
            .await
        }
    }
}

async fn abnormal(
    effect: ToolEffect,
    scope: &crate::ToolScope,
    store: &SessionStore,
    limits: &ToolLimits,
    code: &str,
    message: &str,
) -> Dispatch {
    if effect == ToolEffect::Resumable
        && store
            .current_operation(scope)
            .await
            .map_or(true, |op| op.is_some_and(|op| op.status.is_open()))
    {
        return Dispatch::Unknown("TOOL_OUTCOME_UNKNOWN");
    }
    match effect {
        ToolEffect::ReadOnly | ToolEffect::Resumable => {
            Dispatch::Settled(limits.settle(Err(ToolError {
                code: code.into(),
                message: message.into(),
            })))
        }
        ToolEffect::Mutating => Dispatch::Unknown("TOOL_OUTCOME_UNKNOWN"),
    }
}

async fn verify_artifacts(
    store: &ArtifactStore,
    scope: &crate::ToolScope,
    outcome: &ToolOutcome,
) -> Result<(), ToolError> {
    let Some(ids) = outcome.metadata.get("artifact_ids") else {
        return Ok(());
    };
    let invalid = |message: &str| ToolError {
        code: CODE_ARTIFACT_INVALID_INPUT.into(),
        message: message.into(),
    };
    let list = ids
        .as_array()
        .ok_or_else(|| invalid("metadata.artifact_ids must be an array of strings"))?;
    for id in list {
        let id = id
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("metadata.artifact_ids entries must be non-empty strings"))?;
        store
            .verify_in_family(
                &scope.owner_id,
                &scope.workspace_id,
                &scope.root_session_id,
                id,
            )
            .await?;
    }
    Ok(())
}
