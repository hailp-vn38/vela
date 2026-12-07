//! Operator-triggered wiki ingestion of one source, as a Task of the `wiki_root` agent.

use orchestrator::{CreateTask, Orchestrator, ScopeFilter, Task, TaskFilter, TaskSource};

use super::TaskFlowError;
use super::autoflow::ledger::CollectionLedger;
use super::wiki_agents::WIKI_WRITER_AGENTS;
use crate::app::AppState;

/// Ledger of collected items in `voice-agent.db`, when the database is open.
pub(crate) fn collection_ledger(state: &AppState) -> Option<CollectionLedger> {
    state
        .database
        .as_ref()
        .map(|database| CollectionLedger::new(database.pool().clone()))
}

/// Starts a wiki ingestion Task for `source_id`. An unfinished `wiki_root` Task is returned
/// instead of a competing duplicate.
pub(crate) async fn submit_wiki_source_analysis(
    orchestrator: &Orchestrator,
    ledger: Option<&CollectionLedger>,
    source_id: &str,
) -> Result<Task, TaskFlowError> {
    let root = WIKI_WRITER_AGENTS[0];
    let active = TaskFilter {
        agent_id: Some(root.to_owned()),
        active_only: true,
        scope: ScopeFilter::Any,
        limit: Some(1),
        ..Default::default()
    };
    if let Some(task) = orchestrator
        .tasks()
        .list(&active)
        .await?
        .items
        .into_iter()
        .next()
    {
        return Ok(task);
    }
    let prompt = format!(
        "[AUTO-FLOW: NEW SOURCES DETECTED]\n\
         Hãy điều phối subagent `wiki_ingestor` để ingest tài liệu `{source_id}` từ `sources/` sang `wiki/`, \
         sau đó gọi `wiki_curator` để tổng hợp Synthesis và chạy `wiki_lint`."
    );
    let mut request = CreateTask::new(
        format!("Phân tích & Ingest nguồn Wiki: {source_id}"),
        prompt,
    );
    request.root_agent = Some(root.to_owned());
    request.source = TaskSource::Autoflow;
    let task = orchestrator.tasks().create(request).await?;
    // An explicit operator ingest opts the source back into auto-flow once the Task exists.
    if let Some(ledger) = ledger {
        ledger
            .resume_for_source_path(source_id)
            .await
            .map_err(|error| TaskFlowError::Config(error.to_string()))?;
    }
    Ok(task)
}
