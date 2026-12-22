//! The Admin restart against the real binary: the process replaces itself and serves again.
#![cfg(unix)]

#[path = "support/admin_auth.rs"]
mod admin_auth;

use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;

/// Ends the server also when an assertion fails.
struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn settings(client: &Client, base: &str, token: &str) -> Option<Value> {
    let response = client
        .get(format!("{base}/api/admin/system/settings"))
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.ok()
}

#[tokio::test]
async fn restart_brings_the_same_process_back_with_the_saved_settings() {
    let directory = std::env::temp_dir().join(format!("vela-restart-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = directory.join("config.toml");
    std::fs::write(
        &config,
        format!(
            r#"
[server]
bind = "127.0.0.1:{port}"
public_ws_url = "ws://127.0.0.1:{port}/voice/v1/"
[database]
url = "sqlite://{}/vela.db"
[api]
enabled = true
jwt_secret = "restart-test-signing-secret-0123456789"
"#,
            directory.display()
        ),
    )
    .unwrap();
    // Relative data directories land in the temporary one.
    let mut server = Server(
        std::process::Command::new(env!("CARGO_BIN_EXE_vela-server"))
            .current_dir(&directory)
            .env("VELA_CONFIG", &config)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let base = format!("http://127.0.0.1:{port}");
    let client = Client::new();
    tokio::time::timeout(Duration::from_secs(60), async {
        while client.get(format!("{base}/health")).send().await.is_err() {
            assert!(server.0.try_wait().unwrap().is_none(), "the server exited");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the server starts");
    let restart = format!("{base}/api/admin/system/restart");
    let anonymous = client.post(&restart).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let token = admin_auth::admin_web_token(&client, &base).await;
    let before = settings(&client, &base, &token).await.unwrap();
    let mut features = before["settings"]["features"].clone();
    features["inference_api"] = json!(true);
    let saved: Value = client
        .put(format!("{base}/api/admin/system/settings/features"))
        .bearer_auth(&token)
        .header("if-match", "\"1\"")
        .json(&json!({"values": features}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved["restart_sections"], json!(["features"]));

    let accepted = client.post(&restart).bearer_auth(&token).send().await;
    assert_eq!(accepted.unwrap().status(), StatusCode::ACCEPTED);
    // The old token still works, so the web page needs no new sign-in.
    let after = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(now) = settings(&client, &base, &token).await
                && now["boot_id"] != before["boot_id"]
            {
                return now;
            }
            assert!(server.0.try_wait().unwrap().is_none(), "the server exited");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the server comes back");
    assert_eq!(after["restart_sections"], json!([]));
    let models = client.get(format!("{base}/v1/models")).send().await;
    assert_eq!(models.unwrap().status(), StatusCode::UNAUTHORIZED);
    drop(server);
    let _ = std::fs::remove_dir_all(directory);
}
