//! What the loop does next, from the vault's own state (spec D9 items 2 to 5).

use std::time::Duration;

use ::wiki::{BrokenLinkItem, IncompleteIngestItem, IngestState, LintReport, Wiki, WikiError};

use super::signature::Signature;
use super::{AutoFlow, FlowError, MAX_SOURCE_ATTEMPTS, RECENT_INGESTED_CONTEXT, attempts, review};
use crate::database::wiki_reviews::WikiReview;

pub(super) enum Step {
    Ingest {
        path: String,
        incomplete: Option<IncompleteIngestItem>,
        recent_same_topic: Vec<String>,
    },
    /// Compare the pages of an ingested source with it.
    Review(WikiReview),
    /// Correct what the review found.
    Repair(WikiReview),
    Synthesis {
        signature: Signature,
        unsynthesized_topics: Vec<String>,
        broken_links: Vec<BrokenLinkItem>,
        orphans: Vec<String>,
    },
    /// Sources are still being copied in: look again after this long.
    Settle(Duration),
    Idle,
}

/// Runs vault code that reads the disk off the async threads.
pub(super) async fn on_wiki<T: Send + 'static>(
    wiki: &Wiki,
    work: impl FnOnce(&Wiki) -> Result<T, WikiError> + Send + 'static,
) -> Result<T, FlowError> {
    let wiki = wiki.clone();
    Ok(tokio::task::spawn_blocking(move || work(&wiki)).await??)
}

/// Sources of the same topic folder as `path` that have nothing left to ingest, newest first.
fn recent_same_topic(state: &IngestState, path: &str) -> Vec<String> {
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut same_topic: Vec<_> = state
        .ingested_sources
        .iter()
        .filter(|source| source.path.rsplit_once('/').map_or("", |(f, _)| f) == folder)
        .collect();
    same_topic.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(a.path.cmp(&b.path)));
    same_topic
        .into_iter()
        .take(RECENT_INGESTED_CONTEXT)
        .map(|source| source.path.clone())
        .collect()
}

/// Sources an operator parked (by path or by video id).
pub(super) async fn deferred_paths(flow: &AutoFlow) -> Result<Vec<String>, FlowError> {
    let mut paths = flow.ledger.deferred_paths().await?;
    let video_ids = flow.ledger.deferred_video_ids().await?;
    if !video_ids.is_empty() {
        let sources = on_wiki(&flow.wiki, |wiki| {
            wiki.maintain().sources_by_frontmatter("video_id")
        })
        .await?;
        paths.extend(
            sources
                .into_iter()
                .filter(|(_, video_id)| video_ids.contains(video_id))
                .map(|(path, _)| path),
        );
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

pub(super) async fn next_step(
    flow: &AutoFlow,
    last_signature: Option<&Signature>,
) -> Result<Step, FlowError> {
    let (state, lint): (IngestState, LintReport) = on_wiki(&flow.wiki, |wiki| {
        let maintain = wiki.maintain();
        Ok((maintain.ingest_state()?, maintain.lint()?))
    })
    .await?;
    let deferred = deferred_paths(flow).await?;
    flow.shared
        .retain_saved(|path| state.pending.iter().any(|source| source.path == path));
    let settle = flow.shared.settle();

    let mut quarantined = Vec::new();
    let mut waiting_for_copy = false;
    for source in state.pending.iter().filter(|s| !deferred.contains(&s.path)) {
        // A tool-saved file is complete, so only copied files wait.
        if settle.remaining.is_some() && !settle.tool_saved.contains(&source.path) {
            waiting_for_copy = true;
            continue;
        }
        if attempts::count(flow, &source.path, true).await? >= MAX_SOURCE_ATTEMPTS {
            quarantined.push(source.path.clone());
            continue;
        }
        return Ok(Step::Ingest {
            path: source.path.clone(),
            incomplete: source.incomplete.clone(),
            recent_same_topic: recent_same_topic(&state, &source.path),
        });
    }

    // Before the synthesis, which must not build on pages that are wrong.
    if let Some(step) = review::next_step(flow, &state, &deferred).await? {
        return Ok(step);
    }

    let needs_synthesis = !state.unsynthesized_topics.is_empty()
        || !lint.broken_links.is_empty()
        || !lint.orphan_wiki_pages.is_empty();
    if let Some(remaining) = settle.remaining
        && (waiting_for_copy || needs_synthesis)
    {
        return Ok(Step::Settle(remaining));
    }
    if !needs_synthesis {
        return Ok(Step::Idle);
    }
    let signature = Signature::capture(&state, &lint, &quarantined, &deferred);
    if last_signature == Some(&signature) {
        return Ok(Step::Idle);
    }
    Ok(Step::Synthesis {
        signature,
        unsynthesized_topics: state.unsynthesized_topics,
        broken_links: lint.broken_links,
        orphans: lint.orphan_wiki_pages,
    })
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
