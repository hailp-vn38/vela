//! Fingerprint of what a synthesis Task would work on, so the same state is not tried twice
//! (spec D9 item 9). The quarantine and deferred lists are part of it: when the queue changes
//! the signature changes even if the vault does not.

use ::wiki::{IngestState, LintReport};

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::type_complexity)]
pub(super) struct Signature {
    sources: usize,
    pages: usize,
    pending: Vec<(String, Option<(bool, Vec<String>)>)>,
    unsynthesized_topics: Vec<String>,
    broken_links: Vec<(String, String, usize)>,
    orphans: Vec<String>,
    missing_frontmatter: Vec<String>,
    quarantined: Vec<String>,
    deferred: Vec<String>,
}

fn sorted<T: Ord>(mut items: Vec<T>) -> Vec<T> {
    items.sort();
    items
}

impl Signature {
    pub(super) fn capture(
        state: &IngestState,
        lint: &LintReport,
        quarantined: &[String],
        deferred: &[String],
    ) -> Self {
        Self {
            sources: state.status.sources,
            pages: state.status.pages,
            pending: sorted(
                state
                    .pending
                    .iter()
                    .map(|source| {
                        let detail = source
                            .incomplete
                            .as_ref()
                            .map(|item| (item.source_updated, item.missing_targets.clone()));
                        (source.path.clone(), detail)
                    })
                    .collect(),
            ),
            unsynthesized_topics: sorted(state.unsynthesized_topics.clone()),
            broken_links: sorted(
                lint.broken_links
                    .iter()
                    .map(|link| {
                        (
                            link.source_rel_path.clone(),
                            link.raw_target.clone(),
                            link.line_number,
                        )
                    })
                    .collect(),
            ),
            orphans: sorted(lint.orphan_wiki_pages.clone()),
            missing_frontmatter: sorted(lint.missing_frontmatter_pages.clone()),
            quarantined: sorted(quarantined.to_vec()),
            deferred: sorted(deferred.to_vec()),
        }
    }
}
