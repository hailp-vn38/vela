use super::*;
use serde_json::json;
use tokio::{io::AsyncWriteExt, net::TcpListener};

#[test]
fn provider_health_chillaudio_websocket_endpoint_maps_to_health_url() {
    let endpoint = Url::parse("wss://audio.example:7443/socket?token=private#section").unwrap();
    let url = health_url(endpoint).unwrap();
    assert_eq!(url.as_str(), "https://audio.example:7443/health");
}

#[tokio::test]
async fn provider_health_remote_probe_maps_auth_rate_limit_and_upstream_statuses_without_details() {
    for (status, expected) in [
        (401, HealthSignalKind::Unauthorized),
        (429, HealthSignalKind::RateLimited),
        (503, HealthSignalKind::UpstreamError),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
            let response =
                format!("HTTP/1.1 {status} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::new();
        let outcome = probe_models(client.get(format!("http://{address}/models")), None).await;
        assert!(
            matches!(outcome, ProbeOutcome::Failure { kind, detail: None, .. } if kind == expected)
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn provider_health_remote_probe_checks_configured_model_when_catalog_is_available() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 1024];
        let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
        let body = json!({"data": [{"id": "configured-model"}]}).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    let client = reqwest::Client::new();
    let outcome = probe_models(
        client.get(format!("http://{address}/models")),
        Some("configured-model"),
    )
    .await;
    assert!(matches!(outcome, ProbeOutcome::Success { .. }));
    server.await.unwrap();
}

#[tokio::test]
async fn provider_health_openai_probe_sends_resolved_bearer_credential() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 2048];
        let count = tokio::io::AsyncReadExt::read(&mut stream, &mut request)
            .await
            .unwrap();
        let request = String::from_utf8_lossy(&request[..count]).to_ascii_lowercase();
        assert!(request.contains("authorization: bearer resolved-secret"));
        let response = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        stream.write_all(response.as_bytes()).await.unwrap();
    });
    let client = reqwest::Client::new();
    let credential = crate::database::secrets::SecretValue::new("resolved-secret".into());
    let config = json!({"base_url": format!("http://{address}/v1/")});
    let outcome = openai_models(HealthProbeRequest {
        config: &config,
        credential: Some(&credential),
        client: &client,
        model: None,
    })
    .await;
    assert!(matches!(outcome, ProbeOutcome::Success { .. }));
    server.await.unwrap();
}

#[tokio::test]
async fn provider_health_openai_probe_preserves_base_path_with_or_without_trailing_slash() {
    for base_path in ["/v1", "/v1/"] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            let count = tokio::io::AsyncReadExt::read(&mut stream, &mut request)
                .await
                .unwrap();
            let request = String::from_utf8_lossy(&request[..count]).to_ascii_lowercase();
            assert!(
                request
                    .lines()
                    .next()
                    .unwrap()
                    .starts_with("get /v1/models ")
            );
            assert!(request.contains("authorization: bearer base-path-secret"));
            let response = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::new();
        let credential = crate::database::secrets::SecretValue::new("base-path-secret".into());
        let config = json!({"base_url": format!("http://{address}{base_path}")});
        let outcome = openai_models(HealthProbeRequest {
            config: &config,
            credential: Some(&credential),
            client: &client,
            model: None,
        })
        .await;

        assert!(matches!(outcome, ProbeOutcome::Success { .. }));
        server.await.unwrap();
    }
}
