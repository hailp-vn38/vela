use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

use crate::{
    CrawlReport, CrawlSpec, FetchError, FetchKind, FetchRequest, FetchedPage, KnownPages,
    PageFetcher, StopReason, normalize_url,
};
use crate::{change::content_hash, links::extract_links, scope::Scope};
use crate::{politeness::Politeness, robots::RobotsRules};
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
    let mut politeness = Politeness::default();
    let mut robots_by_origin = HashMap::new();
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
        let crawl_delay = if spec.obey_robots {
            let origin = origin_key(&url);
            if !robots_by_origin.contains_key(&origin) {
                let robots_url = robots_url(&url);
                if !politeness
                    .wait_for_request(&robots_url, spec.min_host_delay, Duration::ZERO, &cancel)
                    .await
                {
                    report.stop = StopReason::Cancelled;
                    break;
                }
                let robots_result = tokio::select! {
                    _ = cancel.cancelled() => {
                        report.stop = StopReason::Cancelled;
                        break;
                    }
                    result = http.fetch(FetchRequest {
                        url: robots_url.clone(),
                        kind: FetchKind::Robots,
                        validators: None,
                    }) => result,
                };
                let rules = match robots_result {
                    Ok(FetchedPage::Body { html, status, .. }) if (200..300).contains(&status) => {
                        HostRobots::Rules(RobotsRules::parse(&html, http.user_agent()))
                    }
                    Ok(FetchedPage::NotModified { .. }) => {
                        report.failed.push((robots_url, FetchError::Http(304)));
                        HostRobots::Blocked
                    }
                    Ok(FetchedPage::Body { status, .. }) if (400..500).contains(&status) => {
                        HostRobots::Rules(RobotsRules::allow_all())
                    }
                    Ok(FetchedPage::Body { status, .. }) => {
                        let error = FetchError::Http(status);
                        report.failed.push((robots_url, error));
                        HostRobots::Blocked
                    }
                    Err(FetchError::Http(status)) if (400..500).contains(&status) => {
                        HostRobots::Rules(RobotsRules::allow_all())
                    }
                    Err(error) => {
                        report.failed.push((robots_url, error));
                        HostRobots::Blocked
                    }
                };
                robots_by_origin.insert(origin.clone(), rules);
            }

            match robots_by_origin.get(&origin) {
                Some(HostRobots::Rules(rules)) if rules.allows(&url) => rules.crawl_delay(),
                Some(HostRobots::Rules(_)) | Some(HostRobots::Blocked) => continue,
                None => unreachable!("robots policy is inserted on first use"),
            }
        } else {
            Duration::ZERO
        };

        if !politeness
            .wait_for_request(&url, spec.min_host_delay, crawl_delay, &cancel)
            .await
        {
            report.stop = StopReason::Cancelled;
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

enum HostRobots {
    Rules(RobotsRules),
    Blocked,
}

fn robots_url(page_url: &Url) -> Url {
    let mut robots_url = page_url.clone();
    robots_url.set_path("/robots.txt");
    robots_url.set_query(None);
    robots_url.set_fragment(None);
    robots_url
}

fn origin_key(url: &Url) -> String {
    url.origin().ascii_serialization()
}
