use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;
use web_crawl::{
    AuthCheck, CrawlSpec, FetchError, FetchRequest, FetchedPage, KnownPage, KnownPages,
    PageFetcher, RenderPolicy, Scope, ScopeRoot, StopReason, Validators, crawl,
};

struct MemoryFetcher {
    pages: HashMap<String, Result<FetchedPage, FetchError>>,
    requests: Mutex<Vec<FetchRequest>>,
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
            requests: Mutex::new(Vec::new()),
        }
    }

    async fn calls(&self) -> Vec<Url> {
        self.requests
            .lock()
            .await
            .iter()
            .map(|request| request.url.clone())
            .collect()
    }

    async fn requests(&self) -> Vec<FetchRequest> {
        self.requests.lock().await.clone()
    }
}

#[async_trait]
impl PageFetcher for MemoryFetcher {
    async fn fetch(&self, request: FetchRequest) -> Result<FetchedPage, FetchError> {
        self.requests.lock().await.push(request.clone());
        self.pages
            .get(request.url.as_str())
            .cloned()
            .unwrap_or_else(|| Err(FetchError::Network("missing fake page".into())))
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
