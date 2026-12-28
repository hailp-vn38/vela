//! A firmware release from upload to a Device that reports running it.
#[path = "support/admin_auth.rs"]
mod admin_auth;
#[path = "device_push/harness.rs"]
mod harness;

use harness::{hex, insert_device};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const BOARD: &str = "bread-compact-wifi";

struct Server {
    base: String,
    database: String,
    token: String,
    client: Client,
    _task: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        // The Admin API comes with the enrollment harness.
        let (base, database, task) = harness::start(Default::default(), true).await;
        let client = Client::new();
        let token = admin_auth::admin_web_token(&client, &base).await;
        insert_device(&database, "esp", true).await;
        Self {
            base,
            database,
            token,
            client,
            _task: task,
        }
    }

    async fn admin(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = self
            .client
            .request(method, format!("{}/api/admin{path}", self.base))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        (
            response.status(),
            response.json().await.unwrap_or(Value::Null),
        )
    }

    async fn put_file(&self, upload: &str, name: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let response = self
            .client
            .put(format!(
                "{}/api/admin/firmware/uploads/{upload}/artifacts/{name}",
                self.base
            ))
            .bearer_auth(&self.token)
            .body(bytes)
            .send()
            .await
            .unwrap();
        (
            response.status(),
            response.json().await.unwrap_or(Value::Null),
        )
    }

    /// Uploads `files` as (kind, bytes) with a truthful manifest.
    async fn upload(&self, board: &str, files: &[(&str, Vec<u8>)]) -> (StatusCode, Value) {
        let upload = uuid::Uuid::new_v4().to_string();
        for (kind, bytes) in files {
            let (status, _) = self
                .put_file(&upload, &format!("{kind}.img"), bytes.clone())
                .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let manifest = manifest(board, files);
        self.put_file(
            &upload,
            "manifest.json",
            serde_json::to_vec(&manifest).unwrap(),
        )
        .await
    }

    async fn ota(&self, device: &str, body: &Value) -> Value {
        let response = self
            .client
            .post(format!("{}/voice/ota/", self.base))
            .header("Device-Id", device)
            .header("Client-Id", "firmware-test")
            .json(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        response.json::<Value>().await.unwrap()["firmware"].clone()
    }

    async fn state(&self, device: &str) -> Value {
        self.admin(Method::GET, &format!("/devices/{device}/firmware"), None)
            .await
            .1
    }

    async fn choose(&self, device: &str, release: &Value) -> (StatusCode, Value) {
        self.admin(
            Method::PUT,
            &format!("/devices/{device}/firmware"),
            Some(json!({ "release_id": release["id"] })),
        )
        .await
    }

    async fn download(&self, url: &Value) -> Vec<u8> {
        let response = self.client.get(url.as_str().unwrap()).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let length = response.content_length();
        let bytes = response.bytes().await.unwrap().to_vec();
        assert_eq!(length, Some(bytes.len() as u64));
        bytes
    }
}

fn manifest(board: &str, files: &[(&str, Vec<u8>)]) -> Value {
    let artifacts: Vec<Value> = files
        .iter()
        .map(|(kind, bytes)| {
            json!({
                "kind": kind,
                "file": format!("{kind}.img"),
                "size": bytes.len(),
                "sha256": hex(&Sha256::digest(bytes)),
            })
        })
        .collect();
    json!({
        "schema_version": 1,
        "status": "succeeded",
        "board_type": board,
        "board_name": board,
        "firmware_version": "1.0.0",
        "artifacts": artifacts,
    })
}

fn image(build: u8) -> Vec<u8> {
    let mut image = vec![0x55; 150_000];
    image[0] = 0xe9;
    image[12..14].copy_from_slice(&9_u16.to_le_bytes());
    image[32..36].copy_from_slice(&0xabcd_5432_u32.to_le_bytes());
    image[48..80].fill(0);
    image[48..53].copy_from_slice(b"2.5.2");
    image[176..208].fill(build);
    image
}

fn esp32(build: u8) -> Value {
    json!({
        "application": { "version": "2.5.2", "elf_sha256": hex(&[build; 32]) },
        "board": { "type": BOARD, "name": BOARD },
        "partition_table": [
            { "label": "ota_0", "type": 0, "subtype": 16, "size": 4_128_768 },
            { "label": "ota_1", "type": 0, "subtype": 17, "size": 4_128_768 }
        ]
    })
}

#[tokio::test]
async fn a_chosen_release_is_downloaded_and_confirmed_by_its_build() {
    let server = Server::start().await;
    let nothing = json!({ "version": "", "url": "" });
    assert_eq!(server.ota("esp", &esp32(1)).await, nothing);

    let full = vec![0xff; 70_000];
    let (status, release) = server
        .upload(BOARD, &[("ota", image(2)), ("full", full.clone())])
        .await;
    assert_eq!(status, StatusCode::CREATED, "{release}");
    assert_eq!(release["version"], "2.5.2", "the image names its version");
    assert_eq!(release["chip_id"], 9);
    assert_eq!(
        server.ota("esp", &esp32(1)).await,
        nothing,
        "not chosen yet"
    );

    let (status, device) = server.choose("esp", &release).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(device["state"], "waiting");

    let offer = server.ota("esp", &esp32(1)).await;
    assert_eq!(
        offer["force"], 1,
        "same version number, so it must be forced"
    );
    assert_eq!(offer["files"].as_array().unwrap().len(), 1);
    let (status, _) = server
        .admin(
            Method::DELETE,
            &format!("/firmware/releases/{}", release["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    assert_eq!(server.download(&offer["url"]).await, image(2));
    assert_eq!(server.state("esp").await["state"], "installing");
    let full_url = offer["url"].as_str().unwrap().replace("/ota", "/full");
    let refused = server.client.get(full_url).send().await.unwrap();
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);

    assert_eq!(server.ota("esp", &esp32(2)).await, nothing);
    assert_eq!(server.state("esp").await["state"], "done");
    let stale = server
        .client
        .get(offer["url"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::NOT_FOUND);
    let (_, list) = server.admin(Method::GET, "/firmware/releases", None).await;
    assert_eq!(list["items"][0]["devices_running"], 1);
    let (status, _) = server.choose("esp", &release).await;
    assert_eq!(status, StatusCode::CONFLICT, "already running");
}

#[tokio::test]
async fn a_release_that_keeps_rolling_back_is_given_up() {
    let server = Server::start().await;
    server.ota("esp", &esp32(1)).await;
    let (_, release) = server.upload(BOARD, &[("ota", image(2))]).await;
    server.choose("esp", &release).await;
    for _ in 0..3 {
        let offer = server.ota("esp", &esp32(1)).await;
        assert_eq!(offer["force"], 1);
        server.download(&offer["url"]).await;
    }
    assert_eq!(server.ota("esp", &esp32(1)).await["url"], "");
    let state = server.state("esp").await;
    assert_eq!(state["state"], "failed");
    assert_eq!(state["error"], "install_failed");

    // Choosing it again starts over.
    server.choose("esp", &release).await;
    assert_eq!(server.ota("esp", &esp32(1)).await["force"], 1);
    let (status, state) = server
        .admin(Method::DELETE, "/devices/esp/firmware", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["state"], Value::Null);
    assert_eq!(server.ota("esp", &esp32(1)).await["url"], "");
}

#[tokio::test]
async fn an_interrupted_download_does_not_count_as_a_failed_install() {
    let server = Server::start().await;
    server.ota("esp", &esp32(1)).await;
    // Larger than every socket buffer on the way, so dropping it leaves the file unsent.
    let mut large = image(2);
    large.resize(4_000_000, 0);
    let (_, release) = server.upload(BOARD, &[("ota", large)]).await;
    server.choose("esp", &release).await;
    for _ in 0..4 {
        let offer = server.ota("esp", &esp32(1)).await;
        let mut response = server
            .client
            .get(offer["url"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        response.chunk().await.unwrap().unwrap();
        drop(response);
        assert_eq!(server.state("esp").await["state"], "downloading");
    }
    assert_eq!(server.state("esp").await["attempts"], 0);
}

#[tokio::test]
async fn a_device_that_never_finishes_a_download_is_given_up() {
    let server = Server::start().await;
    server.ota("esp", &esp32(1)).await;
    let mut large = image(2);
    large.resize(4_000_000, 0);
    let (_, release) = server.upload(BOARD, &[("ota", large)]).await;
    server.choose("esp", &release).await;
    for _ in 0..10 {
        let offer = server.ota("esp", &esp32(1)).await;
        assert_eq!(offer["force"], 1);
        let mut response = server
            .client
            .get(offer["url"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        response.chunk().await.unwrap().unwrap();
    }
    assert_eq!(server.ota("esp", &esp32(1)).await["url"], "");
    let state = server.state("esp").await;
    assert_eq!(state["state"], "failed");
    assert_eq!(state["error"], "download_failed");
}

#[tokio::test]
async fn a_panel_gets_every_file_and_may_wait_with_them() {
    let server = Server::start().await;
    insert_device(&server.database, "panel", true).await;
    let board = "luckfox-86-panel";
    let files = [("app", b"app".to_vec()), ("music", b"music".to_vec())];
    let (status, release) = server.upload(board, &files).await;
    assert_eq!(status, StatusCode::CREATED, "{release}");
    let mut report = json!({
        "application": { "version": "0.1.0", "build_id": "old" },
        "board": { "type": board, "name": board },
        "update": { "poll_seconds": 900 }
    });
    server.ota("panel", &report).await;
    server.choose("panel", &release).await;
    let offer = server.ota("panel", &report).await;
    assert_eq!(offer["build_id"], release["build_id"]);
    assert_eq!(server.download(&offer["files"][0]["url"]).await, b"app");
    assert_eq!(server.state("panel").await["state"], "downloading");
    assert_eq!(server.download(&offer["files"][1]["url"]).await, b"music");

    report["update"]["build_id"] = release["build_id"].clone();
    for _ in 0..5 {
        server.ota("panel", &report).await;
    }
    let state = server.state("panel").await;
    assert_eq!(state["state"], "installing", "it is waiting to be idle");
    assert_eq!(state["attempts"], 0);

    // Running it on trial is not done yet: the panel may still go back.
    let mut trial = report.clone();
    trial["application"]["build_id"] = release["build_id"].clone();
    trial["update"] = json!({ "poll_seconds": 900, "trial": true });
    server.ota("panel", &trial).await;
    assert_eq!(server.state("panel").await["state"], "installing");
    report["update"] = json!({ "poll_seconds": 900 });
    server.ota("panel", &report).await;
    let state = server.state("panel").await;
    assert_eq!(state["state"], "waiting", "it went back to the old build");
    assert_eq!(state["attempts"], 1);
    trial["update"]["trial"] = json!(false);
    server.ota("panel", &trial).await;
    assert_eq!(server.state("panel").await["state"], "done");

    let (status, _) = server.upload(board, &files[..1]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // A new music player alone is a new build.
    let files = [("app", b"app".to_vec()), ("music", b"other".to_vec())];
    let (_, other) = server.upload(board, &files).await;
    assert_ne!(other["build_id"], release["build_id"]);
}

#[tokio::test]
async fn a_release_for_another_board_or_a_single_slot_is_refused() {
    let server = Server::start().await;
    let (_, other) = server
        .upload("bread-compact-wifi-128x64", &[("ota", image(3))])
        .await;
    let (_, release) = server.upload(BOARD, &[("ota", image(2))]).await;
    server.ota("esp", &esp32(1)).await;
    let (status, body) = server.choose("esp", &other).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "firmware_board_mismatch");

    let mut factory = esp32(1);
    factory["partition_table"] = json!([{ "type": 0, "subtype": 0, "size": 3_080_192 }]);
    server.ota("esp", &factory).await;
    let (_, body) = server.choose("esp", &release).await;
    assert_eq!(body["error"]["code"], "firmware_not_updatable");
}

#[tokio::test]
async fn a_broken_upload_leaves_no_release() {
    let server = Server::start().await;
    let image = image(2);
    let mut manifest = manifest(BOARD, &[("ota", image.clone())]);
    let send = |upload: &'static str, manifest: Value| {
        let server = &server;
        async move {
            server
                .put_file(
                    upload,
                    "manifest.json",
                    serde_json::to_vec(&manifest).unwrap(),
                )
                .await
        }
    };
    let (status, body) = send("no-file", manifest.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "firmware_file_missing");

    server.put_file("bad-sum", "ota.img", image).await;
    manifest["artifacts"][0]["sha256"] = json!("00");
    let (_, body) = send("bad-sum", manifest).await;
    assert_eq!(body["error"]["code"], "firmware_checksum_mismatch");

    let (_, body) = server.upload(BOARD, &[("ota", vec![0; 1000])]).await;
    assert_eq!(body["error"]["code"], "firmware_image_invalid");
    let (status, _) = server.put_file("up", "..%2Fescape", vec![1]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, list) = server.admin(Method::GET, "/firmware/releases", None).await;
    assert_eq!(list["items"], json!([]));
}
