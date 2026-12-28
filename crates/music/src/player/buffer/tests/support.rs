use std::{net::SocketAddr, sync::Arc, time::Duration};

use reqwest::Url;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

#[derive(Debug)]
pub(super) struct Request {
    pub host: String,
    pub path: String,
    pub range: Option<(u64, u64)>,
}

pub(super) struct Reply {
    status: u16,
    body: Vec<u8>,
    range: Option<String>,
    stall: bool,
    closed: Option<tokio::sync::mpsc::UnboundedSender<()>>,
}

impl Reply {
    pub fn ok(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            body,
            range: None,
            stall: false,
            closed: None,
        }
    }

    pub fn partial(body: Vec<u8>, start: u64, end: u64, total: usize) -> Self {
        Self {
            status: 206,
            body,
            range: Some(format!("bytes {start}-{end}/{total}")),
            stall: false,
            closed: None,
        }
    }

    pub fn forbidden() -> Self {
        Self {
            status: 403,
            body: Vec::new(),
            range: None,
            stall: false,
            closed: None,
        }
    }

    pub fn stalled() -> Self {
        Self {
            status: 206,
            body: Vec::new(),
            range: Some("bytes 0-65535/65536".into()),
            stall: true,
            closed: None,
        }
    }

    pub fn stalled_with_close(closed: tokio::sync::mpsc::UnboundedSender<()>) -> Self {
        Self {
            status: 206,
            body: Vec::new(),
            range: Some("bytes 0-65535/65536".into()),
            stall: true,
            closed: Some(closed),
        }
    }
}

pub(super) struct MockServer {
    address: SocketAddr,
    task: JoinHandle<()>,
}

impl MockServer {
    pub async fn start<F>(handler: F) -> Self
    where
        F: Fn(Request) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let _ = serve(stream, handler).await;
                });
            }
        });
        Self { address, task }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn url(&self, path: &str) -> Url {
        self.url_on_host(path, "127.0.0.1")
    }

    pub fn url_on_host(&self, path: &str, host: &str) -> Url {
        Url::parse(&format!("http://{host}:{}{path}", self.address.port())).unwrap()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn client_resolving_to(hosts: &[&str], address: SocketAddr) -> reqwest::Client {
    let mut builder = reqwest::Client::builder();
    for host in hosts {
        builder = builder.resolve_to_addrs(host, &[address]);
    }
    builder.build().unwrap()
}

async fn serve<F>(mut stream: TcpStream, handler: Arc<F>) -> std::io::Result<()>
where
    F: Fn(Request) -> Reply + Send + Sync + 'static,
{
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..read]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let request = parse_request(&request);
    let reply = handler(request);
    let range = reply
        .range
        .as_ref()
        .map(|range| format!("Content-Range: {range}\r\n"))
        .unwrap_or_default();
    let headers = format!(
        "HTTP/1.1 {} Test\r\nContent-Length: {}\r\n{range}Connection: close\r\n\r\n",
        reply.status,
        if reply.stall {
            65_536
        } else {
            reply.body.len()
        }
    );
    stream.write_all(headers.as_bytes()).await?;
    if reply.stall {
        let mut byte = [0; 1];
        let _ = tokio::time::timeout(Duration::from_secs(60), stream.read(&mut byte)).await;
        if let Some(closed) = reply.closed {
            let _ = closed.send(());
        }
        return Ok(());
    }
    stream.write_all(&reply.body).await
}

fn parse_request(bytes: &[u8]) -> Request {
    let request = String::from_utf8_lossy(bytes);
    let mut lines = request.lines();
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let _method = first.next();
    let path = first.next().unwrap_or_default().to_string();
    let mut host = String::new();
    let mut range = None;
    for line in lines {
        if let Some(value) = line
            .strip_prefix("Host: ")
            .or_else(|| line.strip_prefix("host: "))
        {
            host = value.trim().to_string();
        }
        if let Some(value) = line
            .strip_prefix("Range: ")
            .or_else(|| line.strip_prefix("range: "))
        {
            range = value
                .trim()
                .strip_prefix("bytes=")
                .and_then(|bounds| bounds.split_once('-'))
                .and_then(|(start, end)| Some((start.parse().ok()?, end.parse().ok()?)));
        }
        if line.is_empty() {
            break;
        }
    }
    Request { host, path, range }
}
