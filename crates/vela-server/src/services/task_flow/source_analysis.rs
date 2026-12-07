//! Operator-triggered wiki ingestion of one source, as the same Task the auto-flow loop creates.

use orchestrator::{Orchestrator, ScopeFilter, Task, TaskFilter};

use super::TaskFlowError;
use super::autoflow::ingest_request;
use super::autoflow::ledger::CollectionLedger;
use super::wiki_agents::is_wiki_task;
use crate::app::AppState;

/// Ledger of collected items in `voice-agent.db`, when the database is open.
pub(crate) fn collection_ledger(state: &AppState) -> Option<CollectionLedger> {
    state
        .database
        .as_ref()
        .map(|database| CollectionLedger::new(database.pool().clone()))
}

/// Starts the auto-flow ingest Task of `source_id`. An unfinished wiki Task is returned instead
/// of a competing one: wiki Tasks never run side by side.
pub(crate) async fn submit_wiki_source_analysis(
    orchestrator: &Orchestrator,
    ledger: Option<&CollectionLedger>,
    source_id: &str,
) -> Result<Task, TaskFlowError> {
    let mut active = TaskFilter {
        active_only: true,
        scope: ScopeFilter::Any,
        ..Default::default()
    };
    loop {
        let page = orchestrator.tasks().list(&active).await?;
        if let Some(task) = page.items.into_iter().find(is_wiki_task) {
            return Ok(task);
        }
        match page.next_cursor {
            Some(cursor) => active.cursor = Some(cursor),
            None => break,
        }
    }
    let task = orchestrator
        .tasks()
        .create(ingest_request(source_id, None, &[]))
        .await?;
    // An explicit operator ingest opts the source back into auto-flow once the Task exists.
    if let Some(ledger) = ledger {
        ledger
            .resume_for_source_path(source_id)
            .await
            .map_err(|error| TaskFlowError::Config(error.to_string()))?;
    }
    Ok(task)
}
