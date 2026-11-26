// Shared by several real-browser test binaries; each uses a different subset.
#![allow(dead_code)]

use std::{
    net::{Ipv6Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header::SET_COOKIE},
    response::{Html, IntoResponse, Redirect},
    routing::get,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream, lookup_host},
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
};
use url::Url;

#[derive(Clone)]
struct Pages {
    image_requests: Arc<AtomicUsize>,
}

pub struct TestServer {
    pub base_url: Url,
    pub image_requests: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

pub async fn start_test_server() -> TestServer {
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let host =
        std::env::var("BROWSER_TEST_HTTP_HOST").unwrap_or_else(|_| "host.docker.internal".into());
    let host = match host.parse::<Ipv6Addr>() {
        Ok(_) => format!("[{host}]"),
        Err(_) => host,
    };
    let base_url = Url::parse(&format!("http://{host}:{port}/")).unwrap();
    let image_requests = Arc::new(AtomicUsize::new(0));
    let pages = Pages {
        image_requests: Arc::clone(&image_requests),
    };
    let router = Router::new()
        .route("/static", get(static_page))
        .route("/javascript", get(javascript_page))
        .route("/redirect", get(|| async { Redirect::temporary("/final") }))
        .route("/final", get(final_page))
        .route("/missing", get(missing_page))
        .route("/cookie", get(cookie_page))
        .route("/images", get(image_page))
        .route("/image.svg", get(image))
        .route("/site-auth-redirect", get(site_auth_redirect))
        .with_state(pages);
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    TestServer {
        base_url,
        image_requests,
        task,
    }
}

impl TestServer {
    pub async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}

async fn static_page() -> impl IntoResponse {
    Html("<!doctype html><title>static</title><body>static-ready</body>")
}

async fn javascript_page() -> impl IntoResponse {
    Html(
        "<!doctype html><title>javascript</title><body><span id=\"status\">loading</span><script>document.getElementById('status').textContent = 'javascript-ready';</script></body>",
    )
}

async fn final_page() -> impl IntoResponse {
    Html("<!doctype html><title>final</title><body>redirect-final</body>")
}

async fn missing_page() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Html("<!doctype html><body>missing</body>"),
    )
}

async fn cookie_page() -> impl IntoResponse {
    let mut headers = HeaderMap::new();
    headers.insert(
        SET_COOKIE,
        HeaderValue::from_static("isolated=first; HttpOnly; SameSite=Lax; Path=/"),
    );
    (headers, Html("<!doctype html><body>cookie-set</body>"))
}

async fn image_page() -> impl IntoResponse {
    Html("<!doctype html><body><img src=\"/image.svg\" alt=\"heavy\"></body>")
}

async fn image(State(pages): State<Pages>) -> impl IntoResponse {
    pages.image_requests.fetch_add(1, Ordering::SeqCst);
    (
        [("content-type", "image/svg+xml")],
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4096\" height=\"4096\"></svg>",
    )
}

async fn site_auth_redirect() -> impl IntoResponse {
    Html(
        "<!doctype html><body>allowed<script>setTimeout(() => { location.href = 'https://outside.invalid/'; }, 250);</script></body>",
    )
}

enum ProxyCommand {
    Cut(oneshot::Sender<()>),
    Restore(oneshot::Sender<()>),
    Stop(oneshot::Sender<()>),
}

pub struct TcpProxy {
    address: SocketAddr,
    commands: mpsc::UnboundedSender<ProxyCommand>,
    task: JoinHandle<()>,
}

impl TcpProxy {
    pub async fn start(endpoint: &str) -> Result<Self, String> {
        let endpoint = Url::parse(endpoint).map_err(|_| "invalid browser endpoint".to_owned())?;
        if endpoint.scheme() != "http" {
            return Err("real-browser TCP proxy requires an HTTP BROWSER_TEST_ENDPOINT".into());
        }
        let host = endpoint
            .host_str()
            .ok_or_else(|| "browser endpoint has no host".to_owned())?;
        let port = endpoint
            .port_or_known_default()
            .ok_or_else(|| "browser endpoint has no port".to_owned())?;
        let upstream = lookup_host((host, port))
            .await
            .map_err(|_| "browser endpoint could not be resolved".to_owned())?
            .next()
            .ok_or_else(|| "browser endpoint did not resolve to an address".to_owned())?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| "could not bind browser test TCP proxy".to_owned())?;
        let address = listener
            .local_addr()
            .map_err(|_| "could not read browser test TCP proxy address".to_owned())?;
        let host_header = format!("localhost:{port}");
        let (commands, mut command_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let mut forwarding = true;
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    command = command_rx.recv() => match command {
                        Some(ProxyCommand::Cut(ack)) => {
                            forwarding = false;
                            connections.abort_all();
                            while connections.join_next().await.is_some() {}
                            let _ = ack.send(());
                        }
                        Some(ProxyCommand::Restore(ack)) => {
                            forwarding = true;
                            let _ = ack.send(());
                        }
                        Some(ProxyCommand::Stop(ack)) => {
                            connections.abort_all();
                            while connections.join_next().await.is_some() {}
                            let _ = ack.send(());
                            break;
                        }
                        None => break,
                    },
                    accepted = listener.accept() => match accepted {
                        Ok((mut client, _)) if forwarding => {
                            let host_header = host_header.clone();
                            connections.spawn(async move {
                                let Ok(mut upstream) = TcpStream::connect(upstream).await else {
                                    return;
                                };
                                if forward_handshake(&mut client, &mut upstream, &host_header).await.is_ok() {
                                    let _ = copy_bidirectional(&mut client, &mut upstream).await;
                                }
                            });
                        }
                        Ok((_client, _)) => {}
                        Err(_) => break,
                    },
                    _ = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Ok(Self {
            address,
            commands,
            task,
        })
    }

    pub fn endpoint(&self) -> String {
        format!("http://{}", self.address)
    }

    pub async fn cut(&self) {
        self.command(ProxyCommand::Cut).await;
    }

    pub async fn restore(&self) {
        self.command(ProxyCommand::Restore).await;
    }

    async fn command(&self, make: impl FnOnce(oneshot::Sender<()>) -> ProxyCommand) {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.commands.send(make(ack_tx)).unwrap();
        ack_rx.await.unwrap();
    }

    pub async fn stop(self) {
        let (ack_tx, ack_rx) = oneshot::channel();
        let _ = self.commands.send(ProxyCommand::Stop(ack_tx));
        let _ = ack_rx.await;
        let _ = self.task.await;
    }
}

async fn forward_handshake(
    client: &mut TcpStream,
    upstream: &mut TcpStream,
    host_header: &str,
) -> Result<(), ()> {
    let mut request = Vec::with_capacity(1024);
    let mut byte = [0; 1];
    while request.len() < 16 * 1024 {
        client.read_exact(&mut byte).await.map_err(|_| ())?;
        request.push(byte[0]);
        if request.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !request.ends_with(b"\r\n\r\n") {
        return Err(());
    }
    let request = String::from_utf8(request).map_err(|_| ())?;
    let mut found_host = false;
    let rewritten = request
        .split("\r\n")
        .map(|line| {
            if line
                .split_once(':')
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case("host"))
            {
                found_host = true;
                format!("Host: {host_header}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n");
    if !found_host {
        return Err(());
    }
    upstream
        .write_all(rewritten.as_bytes())
        .await
        .map_err(|_| ())
}
