use std::collections::{HashSet, VecDeque};

use crate::{
    CrawlReport, CrawlSpec, FetchKind, FetchRequest, FetchedPage, KnownPages, PageFetcher,
    StopReason, normalize_url,
};
use crate::{change::content_hash, links::extract_links, scope::Scope};
use tokio_util::sync::CancellationToken;
use url::Url;

struct Frontier {
    queue: VecDeque<(Url, u32)>,
    seen: HashSet<String>,
}

impl Frontier {
    fn new(spec: &CrawlSpec) -> Self {
        let mut frontier = Self {
            queue: VecDeque::new(),
            seen: HashSet::new(),
        };
        for seed in &spec.seeds {
            frontier.push(seed.clone(), 0, &spec.scope, &spec.seeds);
        }
        frontier
    }

    fn push(&mut self, url: Url, depth: u32, scope: &Scope, seeds: &[Url]) {
        let url = normalize_url(&url);
        if scope.allows(&url, seeds) && self.seen.insert(url.as_str().to_owned()) {
            self.queue.push_back((url, depth));
        }
    }
}

pub(crate) async fn crawl(
    spec: &CrawlSpec,
    known: &KnownPages,
    http: &dyn PageFetcher,
    rendered: Option<&dyn PageFetcher>,
    cancel: CancellationToken,
) -> CrawlReport {
    let mut report = CrawlReport {
        known: known.clone(),
        ..CrawlReport::default()
    };
    let mut frontier = Frontier::new(spec);
    let mut page_count = 0;

    while let Some((url, depth)) = frontier.queue.pop_front() {
        if cancel.is_cancelled() {
            report.stop = StopReason::Cancelled;
            break;
        }
        if page_count >= spec.max_pages {
            report.stop = StopReason::MaxPages;
            break;
        }
        page_count += 1;

        let previous = report.known.get(&url).cloned();

        let fetched = tokio::select! {
            _ = cancel.cancelled() => {
                report.stop = StopReason::Cancelled;
                break;
            }
            fetched = http.fetch(FetchRequest {
                url: url.clone(),
                kind: FetchKind::Page,
                validators: previous.as_ref().map(|page| page.validators.clone()),
            }) => fetched,
        };

        match fetched {
            Ok(FetchedPage::Body {
                final_url,
                html,
                validators,
                ..
            }) => {
                let links = extract_links(&html, &final_url);
                let content_hash = content_hash(&html, spec.content_selector.as_deref());
                report.known.pages.insert(
                    url.as_str().to_owned(),
                    crate::KnownPage {
                        validators,
                        content_hash,
                        links: links.clone(),
                    },
                );
                if depth < spec.max_depth {
                    enqueue_links(&mut frontier, links, depth, spec);
                }

                if previous
                    .as_ref()
                    .is_some_and(|page| page.content_hash == content_hash)
                {
                    report.unchanged += 1;
                } else {
                    report.changed.push(crate::CrawledPage {
                        url,
                        html,
                        content_hash,
                    });
                }
            }
            Ok(FetchedPage::NotModified { .. }) => {
                if let Some(previous) = previous {
                    report.unchanged += 1;
                    if depth < spec.max_depth {
                        enqueue_links(&mut frontier, previous.links, depth, spec);
                    }
                }
            }
            Err(error) => report.failed.push((url, error)),
        }

        if cancel.is_cancelled() {
            report.stop = StopReason::Cancelled;
            break;
        }
    }

    let _ = rendered;
    report
}

fn enqueue_links(frontier: &mut Frontier, links: Vec<Url>, depth: u32, spec: &CrawlSpec) {
    for link in links {
        frontier.push(link, depth + 1, &spec.scope, &spec.seeds);
    }
}
