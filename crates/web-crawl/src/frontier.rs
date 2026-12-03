use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

use crate::{
    AuthCheck, CrawlReport, CrawlSpec, FetchError, FetchKind, FetchRequest, FetchedPage,
    KnownPages, PageFetcher, RenderPolicy, StopReason, normalize_url,
};
use crate::{
    change::{content_hash_in, visible_text},
    links::extract_links_in,
    scope::Scope,
};
use crate::{markup, politeness::Politeness, robots::RobotsRules};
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

        let request = FetchRequest {
            url: url.clone(),
            kind: FetchKind::Page,
            validators: previous.as_ref().map(|page| page.validators.clone()),
        };
        let fetched = match &spec.render {
            RenderPolicy::Never => fetch_with_cancel(http, request, &cancel).await,
            RenderPolicy::Always => match rendered {
                Some(rendered) => fetch_with_cancel(rendered, request, &cancel).await,
                None => Some(Err(FetchError::Unavailable(
                    "rendered fetcher is unavailable".into(),
                ))),
            },
            RenderPolicy::WhenEmpty { min_text_chars } => {
                let Some(http_page) = fetch_with_cancel(http, request, &cancel).await else {
                    report.stop = StopReason::Cancelled;
                    break;
                };
                if let Some(at) = auth_required_at(&spec.auth_check, &url, &http_page) {
                    report.stop = StopReason::AuthRequired { at };
                    break;
                }

                let should_render = matches!(
                    &http_page,
                    Ok(FetchedPage::Body { html, .. })
                        if visible_text(html, spec.content_selector.as_deref())
                            .chars()
                            .count()
                            < *min_text_chars
                );
                let http_validators = match &http_page {
                    Ok(FetchedPage::Body { validators, .. }) if should_render => {
                        Some(validators.clone())
                    }
                    _ => None,
                };
                if should_render {
                    if let Some(rendered) = rendered {
                        // The render is a second request to the same host (C4).
                        if !politeness
                            .wait_for_request(&url, spec.min_host_delay, crawl_delay, &cancel)
                            .await
                        {
                            report.stop = StopReason::Cancelled;
                            break;
                        }
                        let render_request = FetchRequest {
                            url: url.clone(),
                            kind: FetchKind::Page,
                            validators: None,
                        };
                        let Some(rendered_page) =
                            fetch_with_cancel(rendered, render_request, &cancel).await
                        else {
                            report.stop = StopReason::Cancelled;
                            break;
                        };
                        if let Some(at) = auth_required_at(&spec.auth_check, &url, &rendered_page) {
                            report.stop = StopReason::AuthRequired { at };
                            break;
                        }
                        match rendered_page {
                            Ok(FetchedPage::Body {
                                final_url,
                                status,
                                html,
                                ..
                            }) => Some(Ok(FetchedPage::Body {
                                final_url,
                                status,
                                html,
                                validators: http_validators.unwrap_or_default(),
                            })),
                            Ok(FetchedPage::NotModified { .. }) | Err(_) => Some(http_page),
                        }
                    } else {
                        Some(http_page)
                    }
                } else {
                    Some(http_page)
                }
            }
        };
        let Some(fetched) = fetched else {
            report.stop = StopReason::Cancelled;
            break;
        };
        if let Some(at) = auth_required_at(&spec.auth_check, &url, &fetched) {
            report.stop = StopReason::AuthRequired { at };
            break;
        }

        match fetched {
            Ok(FetchedPage::Body {
                final_url,
                html,
                validators,
                ..
            }) => {
                let (links, content_hash) =
                    links_and_hash(&html, &final_url, spec.content_selector.as_deref());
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
                report.seen.push(url.clone());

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
                    report.seen.push(url.clone());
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

    report
}

async fn fetch_with_cancel(
    fetcher: &dyn PageFetcher,
    request: FetchRequest,
    cancel: &CancellationToken,
) -> Option<Result<FetchedPage, FetchError>> {
    let result = tokio::select! {
        _ = cancel.cancelled() => return None,
        result = fetcher.fetch(request) => result,
    };
    // Every fetcher's HTML is checked before any parse, rendered output included.
    Some(match result {
        Ok(FetchedPage::Body { html, .. })
            if markup::exceeds_nesting_limit(&html, markup::MAX_NESTING_DEPTH) =>
        {
            Err(markup::too_deep_error())
        }
        result => result,
    })
}

fn auth_required_at(
    auth_check: &AuthCheck,
    requested_url: &Url,
    result: &Result<FetchedPage, FetchError>,
) -> Option<Url> {
    match result {
        Err(FetchError::Http(status)) if auth_check.status_codes.contains(status) => {
            Some(requested_url.clone())
        }
        Ok(FetchedPage::Body { final_url, .. }) | Ok(FetchedPage::NotModified { final_url })
            if auth_check
                .login_urls
                .iter()
                .any(|pattern| pattern.matches(final_url)) =>
        {
            Some(final_url.clone())
        }
        _ => None,
    }
}

/// Parses the page once for both link extraction and the content hash.
fn links_and_hash(
    html: &str,
    final_url: &Url,
    content_selector: Option<&str>,
) -> (Vec<Url>, [u8; 32]) {
    let document = scraper::Html::parse_document(html);
    (
        extract_links_in(&document, final_url),
        content_hash_in(&document, content_selector),
    )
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
