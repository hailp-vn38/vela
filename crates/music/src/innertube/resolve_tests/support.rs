use std::sync::{Arc, Mutex};

pub(super) struct LocalResponse {
    pub(super) status: u16,
    pub(super) body: String,
    pub(super) content_type: &'static str,
}

pub(super) struct LocalServer {
    pub(super) base_url: String,
    pub(super) cache_dir: tempfile::TempDir,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl LocalServer {
    pub(super) async fn start(responses: Vec<LocalResponse>) -> Self {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let base_url = format!("http://{address}");
        let cache_dir = tempfile::tempdir().unwrap();
        let server_base_url = base_url.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        let task = tokio::spawn(async move {
            for mut response in responses {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 1024];
                let header_end = loop {
                    let count = stream.read(&mut chunk).await.unwrap();
                    assert_ne!(count, 0, "request ended before headers");
                    request.extend_from_slice(&chunk[..count]);
                    if let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        break index + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                while request.len() < header_end + content_length {
                    let count = stream.read(&mut chunk).await.unwrap();
                    assert_ne!(count, 0, "request ended before body");
                    request.extend_from_slice(&chunk[..count]);
                }
                recorded
                    .lock()
                    .unwrap()
                    .push(String::from_utf8(request).unwrap());

                response.body = response.body.replace("{{BASE_URL}}", &server_base_url);
                let reason = match response.status {
                    200 => "OK",
                    _ => "Error",
                };
                let headers = format!(
                    "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nContent-Type: {}\r\nConnection: close\r\n\r\n",
                    response.status,
                    reason,
                    response.body.len(),
                    response.content_type,
                );
                stream.write_all(headers.as_bytes()).await.unwrap();
                stream.write_all(response.body.as_bytes()).await.unwrap();
            }
        });
        Self {
            base_url,
            cache_dir,
            requests,
            task,
        }
    }

    pub(super) async fn finish(self) -> Vec<String> {
        self.task.await.unwrap();
        self.requests.lock().unwrap().clone()
    }
}
