use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;
use web_crawl::{
    AuthCheck, CrawlSpec, FetchError, FetchKind, FetchRequest, FetchedPage, KnownPage, KnownPages,
    PageFetcher, RenderPolicy, Scope, ScopeRoot, StopReason, Validators, crawl,
};

struct MemoryFetcher {
    pages: HashMap<String, Result<FetchedPage, FetchError>>,
    calls: Mutex<Vec<(FetchRequest, tokio::time::Instant)>>,
    user_agent: String,
}

struct HangingFetcher {
    started: tokio::sync::Notify,
}

#[async_trait]
impl PageFetcher for HangingFetcher {
    async fn fetch(&self, _request: FetchRequest) -> Result<FetchedPage, FetchError> {
        self.started.notify_one();
        pending().await
    }
}

impl MemoryFetcher {
    fn new(pages: impl IntoIterator<Item = (Url, Result<FetchedPage, FetchError>)>) -> Self {
        Self {
            pages: pages
                .into_iter()
                .map(|(url, page)| (url.to_string(), page))
                .collect(),
            calls: Mutex::new(Vec::new()),
            user_agent: "VelaCrawler/0.1.0".to_owned(),
        }
    }

    async fn calls(&self) -> Vec<Url> {
        self.calls
            .lock()
            .await
            .iter()
            .map(|(request, _)| request.url.clone())
            .collect()
    }

    async fn requests(&self) -> Vec<FetchRequest> {
        self.calls
            .lock()
            .await
            .iter()
            .map(|(request, _)| request.clone())
            .collect()
    }

    async fn observations(&self) -> Vec<(Url, FetchKind, tokio::time::Instant)> {
        self.calls
            .lock()
            .await
            .iter()
            .map(|(request, time)| (request.url.clone(), request.kind, *time))
            .collect()
    }
}

#[async_trait]
impl PageFetcher for MemoryFetcher {
    async fn fetch(&self, request: FetchRequest) -> Result<FetchedPage, FetchError> {
        self.calls
            .lock()
            .await
            .push((request.clone(), tokio::time::Instant::now()));
        self.pages
            .get(request.url.as_str())
            .cloned()
            .unwrap_or_else(|| Err(FetchError::Network("missing fake page".into())))
    }

    fn user_agent(&self) -> &str {
        &self.user_agent
    }
}

fn body(url: &str, html: &str) -> Result<FetchedPage, FetchError> {
    Ok(FetchedPage::Body {
        final_url: Url::parse(url).unwrap(),
        status: 200,
        html: html.to_owned(),
        validators: Validators::default(),
    })
}

fn spec(seed: Url, scope: Scope, max_pages: usize, max_depth: u32) -> CrawlSpec {
    CrawlSpec {
        seeds: vec![seed],
        scope,
        max_pages,
        max_depth,
        min_host_delay: std::time::Duration::ZERO,
        render: RenderPolicy::Never,
        auth_check: AuthCheck::default(),
        obey_robots: false,
        content_selector: None,
    }
}

#[tokio::test]
async fn crawl_visits_pages_in_breadth_first_order_and_stops_at_max_depth() {
    let root = Url::parse("https://example.com/").unwrap();
    let page_a = Url::parse("https://example.com/a").unwrap();
    let page_b = Url::parse("https://example.com/b").unwrap();
    let page_a_child = Url::parse("https://example.com/a/child").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(root.as_str(), r#"<a href="/a">a</a><a href="/b">b</a>"#),
        ),
        (
            page_a.clone(),
            body(page_a.as_str(), r#"<a href="/a/child">child</a>"#),
        ),
        (page_b.clone(), body(page_b.as_str(), "")),
        (page_a_child, body("https://example.com/a/child", "")),
    ]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::Completed);
    assert_eq!(fetcher.calls().await, vec![root, page_a, page_b]);
}

#[tokio::test]
async fn crawl_never_fetches_out_of_scope_excluded_or_canonical_duplicate_urls() {
    let root = Url::parse("https://example.com/root").unwrap();
    let allowed = Url::parse("https://example.com/root/a").unwrap();
    let query_canonical = Url::parse("https://example.com/root/q?a=1&z=2").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                concat!(
                    r#"<a href="https://EXAMPLE.com:443/root/a#first">first</a>"#,
                    r#"<a href="https://example.com/root/a#second">second</a>"#,
                    r#"<a href="/root/q?z=2&a=1#query-first">query one</a>"#,
                    r#"<a href="/root/q?a=1&z=2#query-second">query two</a>"#,
                    r#"<a href="https://outside.example/root/a">outside</a>"#,
                    r#"<a href="/root/logout">logout</a>"#,
                    r#"<a href="/root/a">canonical</a>"#
                ),
            ),
        ),
        (allowed.clone(), body(allowed.as_str(), "")),
        (query_canonical.clone(), body(query_canonical.as_str(), "")),
    ]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::UrlPrefix(root.clone()),
            exclude: vec![web_crawl::UrlPattern("*/logout*".into())],
        },
        10,
        1,
    );

    let _report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(fetcher.calls().await, vec![root, allowed, query_canonical]);
}

#[tokio::test]
async fn crawl_resolves_base_links_and_ignores_non_http_links() {
    let root = Url::parse("https://example.com/start").unwrap();
    let article = Url::parse("https://example.com/articles/1").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                concat!(
                    r#"<base href="/articles/">"#,
                    r#"<a href="1">article</a>"#,
                    r#"<a href="mailto:help@example.com">mail</a>"#,
                    r#"<a href="javascript:void(0)">script</a>"#,
                    r#"<a href="tel:+123">phone</a>"#
                ),
            ),
        ),
        (article.clone(), body(article.as_str(), "")),
    ]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );

    let _report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(fetcher.calls().await, vec![root, article]);
}

#[tokio::test]
async fn crawl_stops_at_max_pages_and_honors_cancellation() {
    let root = Url::parse("https://example.com/").unwrap();
    let page_a = Url::parse("https://example.com/a").unwrap();
    let page_b = Url::parse("https://example.com/b").unwrap();
    let fetcher = MemoryFetcher::new([(
        root.clone(),
        body(root.as_str(), r#"<a href="/a">a</a><a href="/b">b</a>"#),
    )]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        1,
        2,
    );

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::MaxPages);
    assert_eq!(fetcher.calls().await, vec![root]);

    let cancelled_fetcher = MemoryFetcher::new([
        (page_a.clone(), body(page_a.as_str(), "")),
        (page_b, body("https://example.com/b", "")),
    ]);
    let cancel = CancellationToken::new();
    cancel.cancel();

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &cancelled_fetcher,
        None,
        cancel,
    )
    .await;

    assert_eq!(report.stop, StopReason::Cancelled);
    assert!(cancelled_fetcher.calls().await.is_empty());
}

#[tokio::test]
async fn crawl_cancels_an_in_flight_fetch() {
    let root = Url::parse("https://example.com/").unwrap();
    let spec = Arc::new(spec(
        root,
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    ));
    let fetcher = Arc::new(HangingFetcher {
        started: tokio::sync::Notify::new(),
    });
    let cancel = CancellationToken::new();
    let crawl_task = {
        let spec = Arc::clone(&spec);
        let fetcher = Arc::clone(&fetcher);
        let cancel = cancel.clone();
        tokio::spawn(
            async move { crawl(&spec, &KnownPages::default(), &*fetcher, None, cancel).await },
        )
    };

    fetcher.started.notified().await;
    cancel.cancel();

    let report = tokio::time::timeout(std::time::Duration::from_secs(1), crawl_task)
        .await
        .expect("crawl should stop after cancellation")
        .expect("crawl task should not panic");
    assert_eq!(report.stop, StopReason::Cancelled);
}

#[tokio::test]
async fn crawl_records_page_errors_and_continues_to_the_next_page() {
    let root = Url::parse("https://example.com/").unwrap();
    let broken = Url::parse("https://example.com/broken").unwrap();
    let good = Url::parse("https://example.com/good").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                r#"<a href="/broken">broken</a><a href="/good">good</a>"#,
            ),
        ),
        (broken.clone(), Err(FetchError::Http(503))),
        (good.clone(), body(good.as_str(), "")),
    ]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::Completed);
    assert_eq!(report.failed, vec![(broken.clone(), FetchError::Http(503))]);
    assert_eq!(fetcher.calls().await, vec![root, broken, good]);
}

#[tokio::test]
async fn crawl_reuses_validators_and_cached_links_for_not_modified_pages() {
    let root = Url::parse("https://example.com/").unwrap();
    let child = Url::parse("https://example.com/child").unwrap();
    let stale = Url::parse("https://example.com/previously-seen").unwrap();
    let validators = Validators {
        etag: Some("\"v1\"".into()),
        last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
    };
    let known = KnownPages {
        pages: BTreeMap::from([
            (
                root.as_str().to_owned(),
                KnownPage {
                    validators: validators.clone(),
                    content_hash: [7; 32],
                    links: vec![child.clone()],
                },
            ),
            (
                stale.as_str().to_owned(),
                KnownPage {
                    validators: Validators::default(),
                    content_hash: [8; 32],
                    links: Vec::new(),
                },
            ),
        ]),
    };
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            Ok(FetchedPage::NotModified {
                final_url: root.clone(),
            }),
        ),
        (
            child.clone(),
            body(child.as_str(), "<main>new child</main>"),
        ),
    ]);

    let report = crawl(
        &spec(
            root.clone(),
            Scope {
                root: ScopeRoot::SameHost,
                exclude: Vec::new(),
            },
            10,
            2,
        ),
        &known,
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    let requests = fetcher.requests().await;
    assert_eq!(fetcher.calls().await, vec![root.clone(), child.clone()]);
    assert_eq!(requests[0].validators, Some(validators));
    assert_eq!(report.unchanged, 1);
    assert_eq!(report.changed.len(), 1);
    assert_eq!(report.changed[0].url, child);
    assert!(report.known.pages.contains_key(stale.as_str()));
}

#[tokio::test]
async fn crawl_only_reports_new_or_content_changed_pages() {
    let root = Url::parse("https://example.com/").unwrap();
    let changed = Url::parse("https://example.com/changed").unwrap();
    let first_fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                "<main>the same content<a href='/changed'>child</a></main>",
            ),
        ),
        (
            changed.clone(),
            body(changed.as_str(), "<main>old child content</main>"),
        ),
    ]);
    let crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    let first_report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &first_fetcher,
        None,
        CancellationToken::new(),
    )
    .await;
    let second_fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                "<main>the same content<a href='/changed'>child</a></main>",
            ),
        ),
        (
            changed.clone(),
            body(changed.as_str(), "<main>updated child content</main>"),
        ),
    ]);

    let report = crawl(
        &crawl_spec,
        &first_report.known,
        &second_fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.unchanged, 1);
    assert_eq!(report.changed.len(), 1);
    assert_eq!(report.changed[0].url, changed);
}

#[tokio::test]
async fn crawl_hash_ignores_hidden_and_out_of_content_markup() {
    let root = Url::parse("https://example.com/").unwrap();
    let first = MemoryFetcher::new([(
        root.clone(),
        body(
            root.as_str(),
            concat!(
                "<head><title>first title</title><script>head_nonce()</script></head>",
                "<main> stable <b>visible</b> content ",
                "<input type='hidden' value='first nonce'>",
                "<script>var nonce = 1</script><style>.x{color:red}</style>",
                "<noscript>fallback text</noscript></main>",
                "<article>outside main</article>"
            ),
        ),
    )]);
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    spec.content_selector = Some("main".into());
    let first_report = crawl(
        &spec,
        &KnownPages::default(),
        &first,
        None,
        CancellationToken::new(),
    )
    .await;

    let second = MemoryFetcher::new([(
        root.clone(),
        body(
            root.as_str(),
            concat!(
                "<head><title>second title</title><script>head_nonce(2)</script></head>",
                "<main>stable <b>visible</b> content ",
                "<input type='hidden' value='second nonce'>",
                "<script>var nonce = 2</script><style>.x{color:blue}</style>",
                "<noscript>different fallback text</noscript></main>",
                "<article>different outside content</article>"
            ),
        ),
    )]);
    let second_report = crawl(
        &spec,
        &first_report.known,
        &second,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(first_report.changed.len(), 1);
    assert!(second_report.changed.is_empty());
    assert_eq!(second_report.unchanged, 1);
}

#[tokio::test]
async fn crawl_report_known_pages_round_trips_through_serde() {
    let root = Url::parse("https://example.com/").unwrap();
    let fetcher = MemoryFetcher::new([(
        root.clone(),
        body(
            root.as_str(),
            r#"<main><a href="/child">child</a> stable content</main>"#,
        ),
    )]);
    let report = crawl(
        &spec(
            root.clone(),
            Scope {
                root: ScopeRoot::SameHost,
                exclude: Vec::new(),
            },
            10,
            0,
        ),
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    let encoded = serde_json::to_string(&report.known).unwrap();
    let decoded: KnownPages = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, report.known);
}

#[tokio::test]
async fn crawl_stops_at_auth_required_status_without_reporting_or_fetching_later_pages() {
    let root = Url::parse("https://example.com/").unwrap();
    let first = Url::parse("https://example.com/first").unwrap();
    let second = Url::parse("https://example.com/second").unwrap();
    let later = Url::parse("https://example.com/later").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                r#"<main>root text <a href="/first">first</a><a href="/second">second</a></main>"#,
            ),
        ),
        (
            first.clone(),
            body(
                first.as_str(),
                r#"<main>first text <a href="/later">later</a></main>"#,
            ),
        ),
        (second.clone(), Err(FetchError::Http(401))),
        (later.clone(), body(later.as_str(), "later text")),
    ]);

    let report = crawl(
        &spec(
            root.clone(),
            Scope {
                root: ScopeRoot::SameHost,
                exclude: Vec::new(),
            },
            10,
            2,
        ),
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::AuthRequired { at: second.clone() });
    assert_eq!(report.changed.len(), 2);
    assert_eq!(report.changed[0].url, root);
    assert_eq!(report.changed[1].url, first);
    assert!(report.failed.is_empty());
    assert!(report.known.get(&second).is_none());
    assert_eq!(
        fetcher.calls().await,
        vec![
            Url::parse("https://example.com/").unwrap(),
            Url::parse("https://example.com/first").unwrap(),
            second,
        ]
    );
}

#[tokio::test]
async fn crawl_stops_when_a_page_redirects_to_a_configured_login_url() {
    let root = Url::parse("https://example.com/private").unwrap();
    let login = Url::parse("https://example.com/login?next=%2Fprivate").unwrap();
    let fetcher = MemoryFetcher::new([(root.clone(), body(login.as_str(), "login page"))]);
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.auth_check.login_urls = vec![web_crawl::UrlPattern("*/login*".into())];

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::AuthRequired { at: login });
    assert!(report.changed.is_empty());
    assert!(report.failed.is_empty());
}

#[tokio::test]
async fn crawl_stops_when_the_rendered_fetcher_reports_an_auth_status() {
    let root = Url::parse("https://example.com/private").unwrap();
    let http = MemoryFetcher::new([(root.clone(), body(root.as_str(), "unused HTTP body"))]);
    let rendered = MemoryFetcher::new([(root.clone(), Err(FetchError::Http(403)))]);
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.render = RenderPolicy::Always;

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::AuthRequired { at: root.clone() });
    assert!(report.changed.is_empty());
    assert!(report.failed.is_empty());
    assert!(http.calls().await.is_empty());
    assert_eq!(rendered.calls().await, vec![root]);
}

#[tokio::test]
async fn crawl_does_not_apply_auth_check_to_robots_fetches() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let fetcher = MemoryFetcher::new([
        (robots.clone(), Err(FetchError::Http(401))),
        (root.clone(), body(root.as_str(), "public page")),
    ]);
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.obey_robots = true;

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::Completed);
    assert_eq!(report.changed.len(), 1);
    assert!(report.failed.is_empty());
    assert_eq!(fetcher.calls().await, vec![robots, root]);
}

#[tokio::test]
async fn always_render_uses_only_the_rendered_fetcher() {
    let root = Url::parse("https://example.com/rendered").unwrap();
    let http = MemoryFetcher::new([(root.clone(), body(root.as_str(), "http body"))]);
    let rendered = MemoryFetcher::new([(root.clone(), body(root.as_str(), "rendered body"))]);
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.render = RenderPolicy::Always;

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert!(http.calls().await.is_empty());
    assert_eq!(rendered.calls().await, vec![root.clone()]);
    assert_eq!(report.changed.len(), 1);
    assert_eq!(report.changed[0].html, "rendered body");
}

#[tokio::test]
async fn always_render_without_a_rendered_fetcher_records_unavailable_for_each_seed() {
    let first = Url::parse("https://example.com/first").unwrap();
    let second = Url::parse("https://example.com/second").unwrap();
    let http = MemoryFetcher::new([
        (first.clone(), body(first.as_str(), "http body")),
        (second.clone(), body(second.as_str(), "http body")),
    ]);
    let mut crawl_spec = spec(
        first.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.seeds.push(second.clone());
    crawl_spec.render = RenderPolicy::Always;

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &http,
        None,
        CancellationToken::new(),
    )
    .await;

    assert!(http.calls().await.is_empty());
    assert!(report.changed.is_empty());
    assert_eq!(report.failed.len(), 2);
    assert_eq!(report.failed[0].0, first);
    assert!(matches!(report.failed[0].1, FetchError::Unavailable(_)));
    assert_eq!(report.failed[1].0, second);
    assert!(matches!(report.failed[1].1, FetchError::Unavailable(_)));
}

#[tokio::test]
async fn when_empty_renders_only_short_pages_and_never_renders_not_modified_pages() {
    let root = Url::parse("https://example.com/").unwrap();
    let empty = Url::parse("https://example.com/empty").unwrap();
    let full = Url::parse("https://example.com/full").unwrap();
    let not_modified = Url::parse("https://example.com/not-modified").unwrap();
    let empty_validators = Validators {
        etag: Some("\"http-empty-v1\"".into()),
        last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
    };
    let http = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                concat!(
                    "<main>root content ",
                    "<a href='/empty'>empty</a> ",
                    "<a href='/full'>full</a> ",
                    "<a href='/not-modified'>cached</a></main>"
                ),
            ),
        ),
        (
            empty.clone(),
            Ok(FetchedPage::Body {
                final_url: empty.clone(),
                status: 200,
                html: "<main><script>hidden text</script></main>".into(),
                validators: empty_validators.clone(),
            }),
        ),
        (
            full.clone(),
            body(full.as_str(), "<main>enough visible words</main>"),
        ),
        (
            not_modified.clone(),
            Ok(FetchedPage::NotModified {
                final_url: not_modified.clone(),
            }),
        ),
    ]);
    let rendered = MemoryFetcher::new([(
        empty.clone(),
        body(empty.as_str(), "<main>rendered content</main>"),
    )]);
    let known = KnownPages {
        pages: BTreeMap::from([(
            not_modified.as_str().to_owned(),
            KnownPage {
                validators: Validators {
                    etag: Some("\"cached\"".into()),
                    last_modified: None,
                },
                content_hash: [1; 32],
                links: Vec::new(),
            },
        )]),
    };
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    crawl_spec.render = RenderPolicy::WhenEmpty { min_text_chars: 8 };

    let report = crawl(
        &crawl_spec,
        &known,
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(
        rendered.calls().await,
        vec![empty.clone()],
        "only the page with fewer than the threshold should be rendered"
    );
    assert!(
        report
            .changed
            .iter()
            .any(|page| page.url == empty && page.html.contains("rendered content"))
    );
    assert_eq!(
        report.known.get(&empty).unwrap().validators,
        empty_validators
    );
    assert_eq!(report.unchanged, 1);
}

#[tokio::test]
async fn when_empty_keeps_the_http_page_when_rendering_fails() {
    let root = Url::parse("https://example.com/empty").unwrap();
    let http_page = body(root.as_str(), "<main>tiny</main>").unwrap();
    let http = MemoryFetcher::new([(root.clone(), Ok(http_page.clone()))]);
    let rendered =
        MemoryFetcher::new([(root.clone(), Err(FetchError::Unavailable("offline".into())))]);
    let mut crawl_spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        0,
    );
    crawl_spec.render = RenderPolicy::WhenEmpty { min_text_chars: 8 };

    let report = crawl(
        &crawl_spec,
        &KnownPages::default(),
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(rendered.calls().await, vec![root.clone()]);
    assert_eq!(report.changed.len(), 1);
    assert_eq!(report.changed[0].html, "<main>tiny</main>");
    assert!(report.failed.is_empty());
}
#[tokio::test]
async fn crawl_uses_robots_rules_and_does_not_fetch_disallowed_urls() {
    let root = Url::parse("https://example.com/index").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let allowed = Url::parse("https://example.com/public/page").unwrap();
    let disallowed = Url::parse("https://example.com/private/page").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            robots.clone(),
            body(
                robots.as_str(),
                "User-agent: *\nDisallow: /private/\nAllow: /public/",
            ),
        ),
        (
            root.clone(),
            body(
                root.as_str(),
                r#"<a href="/public/page">public</a><a href="/private/page">private</a>"#,
            ),
        ),
        (allowed.clone(), body(allowed.as_str(), "")),
        (disallowed, body("https://example.com/private/page", "")),
    ]);
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert!(report.failed.is_empty());
    assert_eq!(fetcher.calls().await, vec![robots, root, allowed]);
}

#[tokio::test]
async fn crawl_skips_robots_when_obey_robots_is_false() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let fetcher = MemoryFetcher::new([
        (root.clone(), body(root.as_str(), "")),
        (
            robots.clone(),
            body(robots.as_str(), "User-agent: *\nDisallow: /"),
        ),
    ]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );

    crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(fetcher.calls().await, vec![root]);
}

#[tokio::test(start_paused = true)]
async fn crawl_waits_for_minimum_host_delay_between_robots_and_pages() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let page = Url::parse("https://example.com/page").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            robots.clone(),
            body(robots.as_str(), "User-agent: *\nAllow: /"),
        ),
        (
            root.clone(),
            body(root.as_str(), r#"<a href="/page">page</a>"#),
        ),
        (page.clone(), body(page.as_str(), "")),
    ]);
    let mut spec = spec(
        root,
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;
    spec.min_host_delay = std::time::Duration::from_secs(5);

    crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    let calls = fetcher.observations().await;
    assert_eq!(
        calls
            .iter()
            .map(|(url, _, _)| url.clone())
            .collect::<Vec<_>>(),
        vec![robots, Url::parse("https://example.com/").unwrap(), page]
    );
    assert!(
        calls
            .windows(2)
            .all(|window| window[1].2.duration_since(window[0].2)
                >= std::time::Duration::from_secs(5))
    );
}

#[tokio::test(start_paused = true)]
async fn crawl_delay_overrides_the_smaller_minimum_host_delay() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let page = Url::parse("https://example.com/page").unwrap();
    let fetcher = MemoryFetcher::new([
        (
            robots.clone(),
            body(robots.as_str(), "User-agent: *\nAllow: /\nCrawl-delay: 10"),
        ),
        (
            root.clone(),
            body(root.as_str(), r#"<a href="/page">page</a>"#),
        ),
        (page.clone(), body(page.as_str(), "")),
    ]);
    let mut spec = spec(
        root,
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;
    spec.min_host_delay = std::time::Duration::from_secs(2);

    crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    let calls = fetcher.observations().await;
    assert_eq!(calls.len(), 3);
    assert!(calls.windows(2).all(
        |window| window[1].2.duration_since(window[0].2) >= std::time::Duration::from_secs(10)
    ));
}

#[tokio::test]
async fn robots_client_errors_allow_crawling_but_server_errors_fail_closed() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let allowed_fetcher = MemoryFetcher::new([
        (robots.clone(), Err(FetchError::Http(404))),
        (root.clone(), body(root.as_str(), "")),
    ]);
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;

    let allowed_report = crawl(
        &spec,
        &KnownPages::default(),
        &allowed_fetcher,
        None,
        CancellationToken::new(),
    )
    .await;
    assert_eq!(
        allowed_fetcher.calls().await,
        vec![robots.clone(), root.clone()]
    );
    assert!(allowed_report.failed.is_empty());

    let failed_fetcher = MemoryFetcher::new([
        (robots.clone(), Err(FetchError::Http(503))),
        (root.clone(), body(root.as_str(), "")),
    ]);
    let failed_report = crawl(
        &spec,
        &KnownPages::default(),
        &failed_fetcher,
        None,
        CancellationToken::new(),
    )
    .await;
    assert_eq!(failed_fetcher.calls().await, vec![robots.clone()]);
    assert_eq!(failed_report.failed, vec![(robots, FetchError::Http(503))]);

    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let network_fetcher = MemoryFetcher::new([
        (robots.clone(), Err(FetchError::Network("offline".into()))),
        (root.clone(), body(root.as_str(), "")),
    ]);
    let network_report = crawl(
        &spec,
        &KnownPages::default(),
        &network_fetcher,
        None,
        CancellationToken::new(),
    )
    .await;
    assert_eq!(network_fetcher.calls().await, vec![robots.clone()]);
    assert_eq!(
        network_report.failed,
        vec![(robots, FetchError::Network("offline".into()))]
    );
}

#[tokio::test]
async fn robots_request_uses_http_fetcher_and_ignores_auth_status() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let http = MemoryFetcher::new([
        (robots.clone(), Err(FetchError::Http(401))),
        (root.clone(), body(root.as_str(), "")),
    ]);
    let rendered = MemoryFetcher::new([(root.clone(), body(root.as_str(), "rendered"))]);
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;
    spec.render = RenderPolicy::Always;

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.stop, StopReason::Completed);
    assert_eq!(
        http.observations().await.first().map(|(_, kind, _)| *kind),
        Some(FetchKind::Robots)
    );
    assert!(
        rendered
            .observations()
            .await
            .iter()
            .all(|(_, kind, _)| *kind != FetchKind::Robots)
    );
}

#[tokio::test]
async fn crawl_selects_robots_group_for_the_http_user_agent() {
    let root = Url::parse("https://example.com/").unwrap();
    let robots = Url::parse("https://example.com/robots.txt").unwrap();
    let private = Url::parse("https://example.com/private/page").unwrap();
    let blocked = Url::parse("https://example.com/blocked/page").unwrap();
    let mut fetcher = MemoryFetcher::new([
        (
            robots.clone(),
            body(
                robots.as_str(),
                concat!(
                    "User-agent: OtherBot\nDisallow: /private\n",
                    "User-agent: VelaCrawler\nDisallow: /blocked\n",
                    "User-agent: *\nDisallow: /private\n"
                ),
            ),
        ),
        (
            root.clone(),
            body(
                root.as_str(),
                r#"<a href="/private/page">private</a><a href="/blocked/page">blocked</a>"#,
            ),
        ),
        (private.clone(), body(private.as_str(), "")),
        (blocked, body("https://example.com/blocked/page", "")),
    ]);
    fetcher.user_agent = "VelaCrawler/0.1.0 (+https://example.com/bot)".to_owned();
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );
    spec.obey_robots = true;

    crawl(
        &spec,
        &KnownPages::default(),
        &fetcher,
        None,
        CancellationToken::new(),
    )
    .await;

    assert_eq!(fetcher.calls().await, vec![robots, root, private]);
}

#[tokio::test(start_paused = true)]
async fn when_empty_render_waits_for_the_minimum_host_delay() {
    let root = Url::parse("https://example.com/").unwrap();
    let http = MemoryFetcher::new([(root.clone(), body(root.as_str(), "<main></main>"))]);
    let rendered = MemoryFetcher::new([(
        root.clone(),
        body(root.as_str(), "<main>rendered content</main>"),
    )]);
    let mut spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        1,
        0,
    );
    spec.render = RenderPolicy::WhenEmpty { min_text_chars: 5 };
    spec.min_host_delay = std::time::Duration::from_secs(5);

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &http,
        Some(&rendered),
        CancellationToken::new(),
    )
    .await;

    assert_eq!(report.changed.len(), 1);
    let http_at = http.observations().await[0].2;
    let rendered_at = rendered.observations().await[0].2;
    assert!(rendered_at.duration_since(http_at) >= std::time::Duration::from_secs(5));
}

#[tokio::test]
async fn deeply_nested_pages_fail_without_being_parsed_or_reported() {
    let root = Url::parse("https://example.com/").unwrap();
    let html = format!("<main>{}text", "<div>".repeat(2_000));
    let http = MemoryFetcher::new([(root.clone(), body(root.as_str(), &html))]);
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        1,
        0,
    );

    let report = crawl(
        &spec,
        &KnownPages::default(),
        &http,
        None,
        CancellationToken::new(),
    )
    .await;

    assert!(report.changed.is_empty());
    assert!(report.seen.is_empty());
    assert!(matches!(
        report.failed.as_slice(),
        [(url, FetchError::Blocked(_))] if url == &root
    ));
}

#[tokio::test]
async fn report_seen_lists_body_and_not_modified_pages_but_not_failures() {
    let root = Url::parse("https://example.com/").unwrap();
    let cached = Url::parse("https://example.com/cached").unwrap();
    let broken = Url::parse("https://example.com/broken").unwrap();
    let http = MemoryFetcher::new([
        (
            root.clone(),
            body(
                root.as_str(),
                "<main><a href='/cached'>c</a><a href='/broken'>b</a></main>",
            ),
        ),
        (
            cached.clone(),
            Ok(FetchedPage::NotModified {
                final_url: cached.clone(),
            }),
        ),
        (broken.clone(), Err(FetchError::Http(500))),
    ]);
    let known = KnownPages {
        pages: BTreeMap::from([(
            cached.as_str().to_owned(),
            KnownPage {
                validators: Validators {
                    etag: Some("\"v1\"".into()),
                    last_modified: None,
                },
                content_hash: [1; 32],
                links: Vec::new(),
            },
        )]),
    };
    let spec = spec(
        root.clone(),
        Scope {
            root: ScopeRoot::SameHost,
            exclude: Vec::new(),
        },
        10,
        1,
    );

    let report = crawl(&spec, &known, &http, None, CancellationToken::new()).await;

    assert_eq!(report.seen, vec![root, cached]);
    assert_eq!(report.failed.len(), 1);
}
