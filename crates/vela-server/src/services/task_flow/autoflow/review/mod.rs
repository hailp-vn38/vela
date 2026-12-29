//! Review of ingested sources (ADR 0197): `wiki_reviewer` compares the pages with the source,
//! `wiki_ingestor` repairs what it found once and the source is reviewed again. No person takes part.

use wiki::IngestState;

use super::plan::{Step, on_wiki};
use super::{AutoFlow, FlowError};
use crate::database::wiki_reviews::{REPAIR, WikiReview};

mod submit;

pub(crate) use submit::WikiReviewSubmitTool;

#[cfg(test)]
#[path = "submit_tests.rs"]
mod submit_tests;

pub(crate) const REVIEWER_AGENT: &str = "wiki_reviewer";

/// Reviews run while the reviewer is switched on, and the ingestor is there to repair.
fn enabled(flow: &AutoFlow) -> bool {
    let agents = flow.orchestrator.agents().ids();
    [REVIEWER_AGENT, "wiki_ingestor"]
        .iter()
        .all(|id| agents.iter().any(|agent| agent == id))
}

/// `path` is about to be ingested: review it afterwards.
pub(super) async fn queue(flow: &AutoFlow, path: &str, restart: bool) -> Result<(), FlowError> {
    if !enabled(flow) {
        return Ok(());
    }
    let source = path.to_owned();
    let page = on_wiki(&flow.wiki, move |wiki| wiki.files().read(&source)).await?;
    flow.reviews.queue(path, &page.revision.0, restart).await?;
    Ok(())
}

/// The next review or repair. Only sources with nothing left to ingest qualify.
pub(super) async fn next_step(
    flow: &AutoFlow,
    state: &IngestState,
    deferred: &[String],
) -> Result<Option<Step>, FlowError> {
    if !enabled(flow) {
        return Ok(None);
    }
    let ready = |review: &WikiReview| {
        let path = &review.source_rel_path;
        !deferred.contains(path) && state.ingested_sources.iter().any(|s| s.path == *path)
    };
    Ok(flow.reviews.open().await?.into_iter().find(ready).map(|r| {
        if r.state == REPAIR {
            Step::Repair(r)
        } else {
            Step::Review(r)
        }
    }))
}
