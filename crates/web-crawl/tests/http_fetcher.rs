#![cfg(feature = "test-util")]

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use http::{HeaderName, HeaderValue};
use tokio::{net::TcpListener, task::JoinHandle};
use url::Url;
use web_crawl::{
    FetchError, FetchKind, FetchRequest, FetchedPage, HttpAuth, HttpCookie, HttpFetcher,
    HttpFetcherConfig, PageFetcher, Validators,
};

#[derive(Clone)]
struct TestState {
    port: u16,
    forwarded_cookies: Arc<Mutex<Vec<Option<String>>>>,
}

async fn redirect_to_localhost(State(state): State<TestState>) -> Redirect {
    Redirect::temporary(&format!("http://localhost:{}/check", state.port))
}

async fn redirect_to_private(State(state): State<TestState>) -> Redirect {
    Redirect::temporary(&format!("http://10.0.0.1:{}/check", state.port))
}

async fn check_cookie(State(state): State<TestState>, headers: HeaderMap) -> Html<&'static str> {
    state.forwarded_cookies.lock().unwrap().push(
        headers
            .get(header::COOKIE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    );
    Html("<main>ok</main>")
}

async fn conditional(headers: HeaderMap) -> Response {
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        == Some("\"v1\"")
        || headers
            .get(header::IF_MODIFIED_SINCE)
            .and_then(|value| value.to_str().ok())
            == Some("Wed, 21 Oct 2015 07:28:00 GMT")
    {
        return StatusCode::NOT_MODIFIED.into_response();
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::ETAG, "\"v1\"")
        .header(header::LAST_MODIFIED, "Wed, 21 Oct 2015 07:28:00 GMT")
        .body(Body::from("<main>page</main>"))
        .unwrap()
}

async fn unauthorized() -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(header::CONTENT_TYPE, "text/html")
        .body(Body::from("login"))
        .unwrap()
}

async fn oversized() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html")
        .body(Body::from("0123456789".repeat(200)))
        .unwrap()
}

async fn plain_text() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("User-agent: *\nDisallow: /private"))
        .unwrap()
}

async fn xhtml() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/xhtml+xml; charset=utf-8")
        .body(Body::from("<main>page</main>"))
        .unwrap()
}

async fn local_server() -> (String, Arc<Mutex<Vec<Option<String>>>>, JoinHandle<()>) {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let forwarded_cookies = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/redirect", get(redirect_to_localhost))
        .route("/redirect-private", get(redirect_to_private))
        .route("/check", get(check_cookie))
        .route("/admin/other", get(check_cookie))
        .route("/conditional", get(conditional))
        .route("/unauthorized", get(unauthorized))
        .route("/oversized", get(oversized))
        .route("/plain", get(plain_text))
        .route("/xhtml", get(xhtml))
        .with_state(TestState {
            port,
            forwarded_cookies: Arc::clone(&forwarded_cookies),
        });
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://127.0.0.1:{port}"), forwarded_cookies, task)
}

fn config(auth: Option<HttpAuth>) -> HttpFetcherConfig {
    HttpFetcherConfig {
        timeout: Duration::from_secs(2),
        max_html_bytes: 1024,
        user_agent: "VelaCrawler/0.1.0 test".into(),
        max_redirects: 3,
        auth,
    }
}

fn local_fetcher(auth: Option<HttpAuth>) -> HttpFetcher {
    HttpFetcher::new(config(auth)).allow_private_ip_for_tests(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

async fn fetch(
    fetcher: &HttpFetcher,
    url: &str,
    kind: FetchKind,
    validators: Option<Validators>,
) -> Result<FetchedPage, FetchError> {
    fetcher
        .fetch(FetchRequest {
            url: Url::parse(url).unwrap(),
            kind,
            validators,
        })
        .await
}

#[tokio::test]
async fn auth_headers_are_not_forwarded_after_redirect_to_an_unlisted_host() {
    let (base, forwarded_cookies, server) = local_server().await;
    let auth = HttpAuth {
        hosts: vec!["127.0.0.1".into()],
        headers: vec![(
            HeaderName::from_static("cookie"),
            HeaderValue::from_static("session=private"),
        )],
    };
    let fetcher = local_fetcher(Some(auth));

    let page = fetch(&fetcher, &format!("{base}/redirect"), FetchKind::Page, None)
        .await
        .unwrap();

    assert!(matches!(page, FetchedPage::Body { status: 200, .. }));
    assert_eq!(*forwarded_cookies.lock().unwrap(), vec![None]);
    server.abort();
}

#[tokio::test]
async fn cookies_are_scoped_to_allowed_host_path_and_https() {
    let (base, forwarded_cookies, server) = local_server().await;
    let fetcher = local_fetcher(None).with_cookies(
        vec!["127.0.0.1".into()],
        vec![
            HttpCookie {
                host: "127.0.0.1".into(),
                name: "session".into(),
                value: "cookie-secret".into(),
                path: "/check".into(),
                secure: false,
            },
            HttpCookie {
                host: "127.0.0.1".into(),
                name: "secure".into(),
                value: "secure-secret".into(),
                path: "/".into(),
                secure: true,
            },
            HttpCookie {
                host: "localhost".into(),
                name: "other".into(),
                value: "other-host-secret".into(),
                path: "/".into(),
                secure: false,
            },
        ],
    );
    let debug = format!("{fetcher:?}");
    for secret in ["cookie-secret", "secure-secret", "other-host-secret"] {
        assert!(!debug.contains(secret));
    }

    fetch(&fetcher, &format!("{base}/check"), FetchKind::Page, None)
        .await
        .unwrap();
    fetch(
        &fetcher,
        &format!("{base}/admin/other"),
        FetchKind::Page,
        None,
    )
    .await
    .unwrap();

    assert_eq!(
        *forwarded_cookies.lock().unwrap(),
        vec![Some("session=cookie-secret".into()), None]
    );
    server.abort();
}

#[tokio::test]
async fn conditional_response_status_content_type_and_size_are_enforced() {
    let (base, _, server) = local_server().await;
    let fetcher = local_fetcher(None);

    let first = fetch(
        &fetcher,
        &format!("{base}/conditional"),
        FetchKind::Page,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(first, FetchedPage::Body { status: 200, .. }));

    let not_modified = fetch(
        &fetcher,
        &format!("{base}/conditional"),
        FetchKind::Page,
        Some(Validators {
            etag: Some("\"v1\"".into()),
            last_modified: None,
        }),
    )
    .await
    .unwrap();
    assert!(matches!(not_modified, FetchedPage::NotModified { .. }));

    let not_modified = fetch(
        &fetcher,
        &format!("{base}/conditional"),
        FetchKind::Page,
        Some(Validators {
            etag: None,
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
        }),
    )
    .await
    .unwrap();
    assert!(matches!(not_modified, FetchedPage::NotModified { .. }));

    assert!(matches!(
        fetch(
            &fetcher,
            &format!("{base}/unauthorized"),
            FetchKind::Page,
            None,
        )
        .await,
        Err(FetchError::Http(401))
    ));
    assert!(matches!(
        fetch(
            &fetcher,
            &format!("{base}/oversized"),
            FetchKind::Page,
            None,
        )
        .await,
        Err(FetchError::TooLarge)
    ));
    assert!(matches!(
        fetch(&fetcher, &format!("{base}/plain"), FetchKind::Page, None).await,
        Err(FetchError::Blocked(_))
    ));
    assert!(matches!(
        fetch(&fetcher, &format!("{base}/plain"), FetchKind::Robots, None).await,
        Ok(FetchedPage::Body { status: 200, .. })
    ));
    assert!(matches!(
        fetch(&fetcher, &format!("{base}/xhtml"), FetchKind::Page, None).await,
        Ok(FetchedPage::Body { status: 200, .. })
    ));
    server.abort();
}

#[tokio::test]
async fn private_addresses_are_blocked_and_private_redirects_are_rechecked() {
    let fetcher = HttpFetcher::new(config(None));
    for url in [
        "http://127.0.0.1/",
        "http://10.0.0.1/",
        "http://169.254.1.1/",
        "http://[::1]/",
        "http://[::ffff:10.0.0.1]/",
    ] {
        assert!(
            matches!(
                fetch(&fetcher, url, FetchKind::Page, None).await,
                Err(FetchError::Blocked(_))
            ),
            "expected block for {url}"
        );
    }

    let (base, _, server) = local_server().await;
    let local = local_fetcher(None);
    assert!(matches!(
        fetch(
            &local,
            &format!("{base}/redirect-private"),
            FetchKind::Page,
            None,
        )
        .await,
        Err(FetchError::Blocked(_))
    ));
    server.abort();
}

#[tokio::test]
async fn credential_debug_output_is_redacted_and_userinfo_is_rejected() {
    let secret = "cookie-secret-do-not-print";
    let auth = HttpAuth {
        hosts: vec!["example.test".into()],
        headers: vec![(
            HeaderName::from_static("cookie"),
            HeaderValue::from_static(secret),
        )],
    };
    assert!(!format!("{:?}", auth).contains(secret));
    assert!(!format!("{:?}", config(Some(auth))).contains(secret));

    let fetcher = HttpFetcher::new(config(None));
    let result = fetch(
        &fetcher,
        "http://user:password@example.test/",
        FetchKind::Page,
        None,
    )
    .await;
    assert!(matches!(result, Err(FetchError::Blocked(_))));
}
