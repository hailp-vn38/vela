//! Summarize the settled prefix of a session and persist a checkpoint.
use super::Env;
use crate::run::compaction::{SUMMARY_SYSTEM, plan};
use crate::store::{NewCheckpoint, RunRecord};
use crate::{AgentDefinition, GatewayError, ModelMessage, ModelRequest, ModelRole, StreamEvent};
use tokio_util::sync::CancellationToken;

/// `Ok(true)`: a new checkpoint was written. `Ok(false)`: nothing left to compact.
pub(super) async fn compact(
    env: &Env,
    run: &RunRecord,
    agent: &AgentDefinition,
    cancel: &CancellationToken,
) -> Result<bool, GatewayError> {
    let context = env
        .store
        .conversation(&run.session_id)
        .await
        .map_err(|_| GatewayError::Protocol)?;
    let Some(plan) = plan(&context, env.runtime.compaction_keep_recent) else {
        return Ok(false);
    };
    env.emitter.feed().ephemeral(
        run.root_session_id(),
        &run.session_id,
        Some(&run.run_id),
        crate::feed::event::COMPACTION_STARTED,
        serde_json::json!({}),
    );
    let request = ModelRequest {
        provider_id: run.provider_id.clone(),
        model_id: run.model_id.clone(),
        system: SUMMARY_SYSTEM.to_owned(),
        messages: vec![ModelMessage::text(ModelRole::User, plan.input)],
        tools: Vec::new(),
        params: agent.llm,
        limits: agent.limits.clone(),
    };
    let response = env
        .gateway
        .complete(&request, cancel, &|_: StreamEvent| {})
        .await?;
    let usage = crate::ModelUsage::or_estimated(response.usage, &request, &response);
    if let Err(error) = env
        .store
        .add_usage(
            &run.run_id,
            usage.input_tokens.unwrap_or_default(),
            usage.output_tokens.unwrap_or_default(),
        )
        .await
    {
        tracing::warn!(%error, "could not record compaction usage");
    }
    let clean = crate::strip_thinking_blocks(&response.text);
    let summary = clean.trim();
    if summary.is_empty() {
        return Err(GatewayError::Protocol);
    }
    let summary = match env.store.session_durable_ledger(&run.session_id).await {
        Ok(Some(ledger)) if !summary.contains("<preserved_artifact_refs>") => {
            format!("{summary}\n{ledger}")
        }
        _ => summary.to_owned(),
    };
    let checkpoint = NewCheckpoint {
        summary,
        keep_from_sequence: plan.keep_from_sequence,
        objective: plan.objective,
        model_ref: format!("{}/{}", run.provider_id, run.model_id),
    };
    let written = env
        .store
        .append_compaction(&run.run_id, &checkpoint)
        .await
        .map_err(|_| GatewayError::Protocol)?;
    if written {
        env.emitter
            .committed_run(
                &run.run_id,
                crate::feed::event::COMPACTION_COMPLETED,
                serde_json::json!({}),
            )
            .await;
    }
    Ok(written)
}
