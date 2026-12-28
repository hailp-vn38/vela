//! Review of ingested sources (ADR 0178): `wiki_reviewer` compares the pages with the source,
//! `wiki_ingestor` repairs what it found once, and what is still wrong goes to a person.

use wiki::IngestState;

use super::plan::{Step, on_wiki};
use super::{AutoFlow, FlowError};
use crate::database::wiki_reviews::{REPAIR, WikiReview};
use crate::services::notification_hub::bridge::from_wiki_review_attention;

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

/// Tells a person about every review that needs them and was not announced yet.
pub(super) async fn announce(flow: &AutoFlow) -> Result<(), FlowError> {
    let Some(hub) = flow.shared.hub.get() else {
        return Ok(());
    };
    for review in flow.reviews.unnotified().await? {
        hub.publish(from_wiki_review_attention(&review)).await?;
        flow.reviews.mark_notified(&review.source_rel_path).await?;
    }
    Ok(())
}
