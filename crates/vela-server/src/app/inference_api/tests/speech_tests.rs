//! `POST /v1/audio/speech` and `InferenceApi::speak` over a fake `TtsProvider` behind the real
//! runtime manager, with real SQLite and real HTTP.

use super::chat_tests::{ScriptedResource, manager_with};
use super::{Harness, create_key, list_models, model_ids, spawn_with_manager};
use crate::{
    audio::PcmF32Mono,
    database::DesiredProvider,
    providers::{
        RuntimeCatalog, TtsDiagnosticRequest, TtsError, TtsProvider, TtsSelection, TtsWorker,
        tts::test_support,
    },
    services::{
        inference_api::{
            Caller, InferenceError,
            speech::{SpeechRequest, SpeechStream},
        },
        provider_runtime::{
            MemoryProfile, PreparedRuntime, RuntimeError, RuntimeMaterializer, RuntimeResource,
        },
    },
    workers::{ProviderRuntimeAdmission, TtsWorkerRuntime, WorkerRuntimeConfig},
};
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

const DEFAULT_VOICE: &str = "vi-VN-HoaiMyNeural";

/// What a sentence does depends on its text: `giữ` waits for `release`, `hỏng` fails, `dài` gives
/// six seconds. Any other sentence gives 0.1 second.
struct FakeTts {
    rate: u32,
    released: Mutex<HashSet<String>>,
    started: Mutex<Vec<(String, TtsSelection)>>,
    cancelled: Mutex<Vec<String>>,
}

#[derive(Clone)]
struct FakeProvider(Arc<FakeTts>);

impl FakeTts {
    fn release(&self, text: &str) {
        self.released.lock().unwrap().insert(text.to_owned());
    }

    fn started(&self) -> Vec<String> {
        let started = self.started.lock().unwrap();
        started.iter().map(|(text, _)| text.clone()).collect()
    }
}

impl TtsProvider for FakeProvider {
    // A compiled adapter, so its voice catalog applies.
    fn adapter(&self) -> &'static str {
        "edge_tts"
    }

    fn validate_diagnostic(&self, _: &TtsDiagnosticRequest) -> Result<(), TtsError> {
        Ok(())
    }

    fn open_worker(&self) -> Result<Box<dyn TtsWorker>, TtsError> {
        let fake = Arc::clone(&self.0);
        Ok(test_support::worker(
            move |request, _, cancelled, on_pcm| {
                let text = &request.text;
                fake.started
                    .lock()
                    .unwrap()
                    .push((text.clone(), request.selection.clone()));
                while text.contains("giữ") && !fake.released.lock().unwrap().contains(text) {
                    if cancelled.load(Ordering::Acquire) {
                        fake.cancelled.lock().unwrap().push(text.clone());
                        return Err(TtsError::Failed);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                if text.contains("hỏng") {
                    return Err(TtsError::Failed);
                }
                let tenths = if text.contains("dài") { 60 } else { 1 };
                let samples = vec![0.25; fake.rate as usize / 10 * tenths];
                // An odd chunk size, so chunk edges never line up with the 2:1 resampler.
                for chunk in samples.chunks(1_001) {
                    on_pcm(PcmF32Mono::new(chunk.to_vec(), fake.rate))?;
                }
                Ok(())
            },
        ))
    }
}

struct TtsMaterializer {
    fake: Arc<FakeTts>,
    workers: usize,
    built: Arc<Mutex<Option<Arc<TtsWorkerRuntime>>>>,
}

impl RuntimeMaterializer for TtsMaterializer {
    fn plan(
        &self,
        _: &DesiredProvider,
    ) -> Result<crate::services::provider_runtime::RuntimePlan, RuntimeError> {
        Ok(crate::services::provider_runtime::RuntimePlan::isolated(
            MemoryProfile::configured(1),
            2,
        ))
    }

    fn build(
        &self,
        snapshot: &DesiredProvider,
        _: Option<PreparedRuntime>,
        quota: ProviderRuntimeAdmission,
        _: Option<&dyn crate::database::secrets::SecretResolver>,
    ) -> Result<Arc<dyn RuntimeResource>, RuntimeError> {
        let runtime = TtsWorkerRuntime::retained_with_admission_and_binding(
            Arc::new(FakeProvider(Arc::clone(&self.fake))),
            WorkerRuntimeConfig {
                max_workers: self.workers,
                voice_reserved_capacity: 1,
                ..WorkerRuntimeConfig::default()
            },
            quota,
            TtsSelection::Voice {
                voice: DEFAULT_VOICE.into(),
                language: "vi-VN".into(),
            },
        )
        .expect("fake TTS pool");
        let runtime = Arc::new(runtime);
        *self.built.lock().unwrap() = Some(Arc::clone(&runtime));
        let mut runtimes = RuntimeCatalog::default();
        runtimes.tts.insert(snapshot.key.clone(), runtime);
        Ok(Arc::new(ScriptedResource(Some(runtimes))))
    }
}

struct Speech {
    h: Harness,
    fake: Arc<FakeTts>,
    built: Arc<Mutex<Option<Arc<TtsWorkerRuntime>>>>,
    caller: Caller,
    secret: String,
}

/// A server with one enabled TTS provider, `edge`, that is also the server default.
async fn speech_with(rate: u32, workers: usize) -> Speech {
    let fake = Arc::new(FakeTts {
        rate,
        released: Mutex::default(),
        started: Mutex::default(),
        cancelled: Mutex::default(),
    });
    let built = Arc::default();
    let manager = manager_with(Arc::new(TtsMaterializer {
        fake: Arc::clone(&fake),
        workers,
        built: Arc::clone(&built),
    }));
    let h = spawn_with_manager(true, Some(manager)).await;
    for (key, enabled) in [("edge", 1), ("edge-off", 0)] {
        sqlx::query(
            "INSERT INTO providers (key,name,type,adapter,config_json,enabled,created_at,updated_at) \
             VALUES (?,?,'tts','edge_tts',?,?,1,1)",
        )
        .bind(key)
        .bind(key)
        .bind(r#"{"voice":"vi-VN-HoaiMyNeural","language":"vi-VN"}"#)
        .bind(enabled)
        .execute(&h.pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO server_provider_defaults (provider_type,provider_source,provider_id,updated_at) \
         SELECT 'tts','database',id,1 FROM providers WHERE key='edge'",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let (key_id, secret) = create_key(&h, "machine").await;
    Speech {
        h,
        fake,
        built,
        caller: Caller { key_id },
        secret,
    }
}

async fn speech() -> Speech {
    speech_with(24_000, 2).await
}

impl Speech {
    async fn speak(&self, input: &str) -> Result<SpeechStream, InferenceError> {
        self.speak_as(input, None).await
    }

    async fn speak_as(
        &self,
        input: &str,
        voice: Option<&str>,
    ) -> Result<SpeechStream, InferenceError> {
        let request = SpeechRequest {
            model: "tts/edge".into(),
            voice: voice.map(str::to_owned),
            input: input.into(),
        };
        self.h.api.speak(&self.caller, request).await
    }

    fn runtime(&self) -> Arc<TtsWorkerRuntime> {
        self.built.lock().unwrap().clone().expect("runtime built")
    }

    async fn post(&self, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/v1/audio/speech", self.h.root))
            .bearer_auth(&self.secret)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    /// `(requests, failures, unknown_usage, input_characters)` of `tts/edge`.
    async fn usage(&self) -> (i64, i64, i64, i64) {
        self.h.api.flush_usage().await.unwrap();
        sqlx::query_as(
            "SELECT SUM(requests), SUM(failures), SUM(unknown_usage), SUM(input_characters) \
             FROM inference_api_usage_hourly WHERE model_id='tts/edge'",
        )
        .fetch_one(&self.h.pool)
        .await
        .unwrap()
    }
}

/// Reads to the end: the samples, and the error when the audio was cut.
async fn read(mut stream: SpeechStream) -> (usize, Option<InferenceError>) {
    let mut samples = 0;
    while let Some(item) = stream.next().await {
        match item {
            Ok(pcm) => samples += pcm.len(),
            Err(cause) => return (samples, Some(cause)),
        }
    }
    (samples, None)
}

async fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting until {what}");
}

#[tokio::test]
async fn first_sentence_is_heard_while_the_second_is_still_synthesized() {
    let s = speech().await;
    let mut stream = s.speak("Câu một. Câu giữ hai.").await.unwrap();
    let mut first = 0;
    while first < 2_400 {
        first += stream.next().await.unwrap().unwrap().len();
    }
    assert_eq!(first, 2_400);

    s.fake.release("Câu giữ hai.");
    assert_eq!(read(stream).await, (2_400, None));
    let characters = "Câu một.Câu giữ hai.".chars().count() as i64;
    assert_eq!(s.usage().await, (1, 0, 0, characters));
}

#[tokio::test]
async fn dropping_the_stream_cancels_the_worker_and_returns_every_slot() {
    let s = speech().await;
    let stream = s.speak("Câu một. Câu giữ hai.").await.unwrap();
    eventually("the second sentence runs", || s.fake.started().len() == 2).await;

    drop(stream);

    let manager = s.h.runtime.clone().unwrap();
    eventually("the lease is back", || {
        manager.accounting().active_leases == 0
    })
    .await;
    assert_eq!(*s.fake.cancelled.lock().unwrap(), ["Câu giữ hai."]);
    assert_eq!(s.runtime().active_leases(), 0);
    assert_eq!(s.runtime().active_work(), 0);
    assert_eq!(s.usage().await.1, 1);
}

#[tokio::test]
async fn a_client_that_does_not_read_holds_no_worker() {
    let s = speech().await;
    let stream = s.speak("Câu dài một. Câu dài hai.").await.unwrap();
    let runtime = s.runtime();
    eventually("the first sentence is done", || {
        runtime.active_leases() == 0
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.fake.started(), ["Câu dài một."]);

    assert_eq!(read(stream).await, (2 * 6 * 24_000, None));
}

#[tokio::test]
async fn voice_goes_first_between_two_sentences() {
    let s = speech().await;
    let mut stream = s.speak("Câu một. Câu giữ hai. Câu ba.").await.unwrap();
    eventually("the second sentence runs", || s.fake.started().len() == 2).await;
    let runtime = s.runtime();
    let voice = runtime.start("Voice giữ.".into()).expect("voice starts");
    s.fake.release("Câu giữ hai.");
    let mut heard = 0;
    while heard < 4_800 {
        heard += stream.next().await.unwrap().unwrap().len();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!s.fake.started().contains(&"Câu ba.".to_owned()));

    s.fake.release("Voice giữ.");
    eventually("voice ends", || {
        while matches!(runtime.poll(voice), Ok(Some(_))) {}
        runtime.poll(voice).is_err()
    })
    .await;
    assert_eq!(read(stream).await, (2_400, None));
}

#[tokio::test]
async fn a_pool_with_one_worker_is_left_to_voice() {
    let s = speech_with(24_000, 1).await;
    assert!(matches!(
        s.speak("Câu một.").await,
        Err(InferenceError::Unavailable)
    ));
    assert!(s.runtime().start("Voice.".into()).is_ok());
}

#[tokio::test]
async fn a_failure_in_the_first_sentence_is_an_error_and_a_later_one_cuts_the_stream() {
    let s = speech().await;
    assert!(matches!(
        s.speak("Câu hỏng. Câu hai.").await,
        Err(InferenceError::Upstream(_))
    ));
    assert_eq!(s.usage().await.1, 1);

    let (samples, cause) = read(s.speak("Câu một. Câu hỏng.").await.unwrap()).await;
    assert_eq!(samples, 2_400);
    assert!(matches!(cause, Some(InferenceError::Upstream(_))));
    let (requests, failures, ..) = s.usage().await;
    assert_eq!((requests, failures), (2, 2));
}

#[tokio::test]
async fn provider_pcm_at_48_khz_is_halved_across_odd_chunks() {
    let s = speech_with(48_000, 2).await;
    let stream = s.speak("Câu một. Câu hai.").await.unwrap();
    assert_eq!(read(stream).await, (4_800, None));
}

#[tokio::test]
async fn voices_are_matched_strictly() {
    let s = speech().await;
    for voice in [None, Some("alloy"), Some("male")] {
        read(s.speak_as("Câu một.", voice).await.unwrap()).await;
    }
    let voices: Vec<_> = {
        let started = s.fake.started.lock().unwrap();
        started
            .iter()
            .map(|(_, selection)| selection.voice().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        voices,
        [DEFAULT_VOICE, DEFAULT_VOICE, "vi-VN-NamMinhNeural"]
    );
    assert!(matches!(
        s.speak_as("Câu một.", Some("nobody")).await,
        Err(InferenceError::InvalidRequest {
            param: Some("voice")
        })
    ));
}

#[tokio::test]
async fn http_streams_wav_and_pcm() {
    let s = speech().await;
    let body = json!({"model": "tts", "input": "Câu một.", "response_format": "wav"});
    let resp = s.post(body).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "audio/wav");
    assert_eq!(resp.headers()["x-accel-buffering"], "no");
    assert!(resp.headers().contains_key("x-request-id"));
    let wav = resp.bytes().await.unwrap();
    assert_eq!(wav.len(), 44 + 4_800);
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[24..28], &24_000_u32.to_le_bytes());
    assert_eq!(&wav[40..44], &[0xFF; 4]);

    let body = json!({
        "model": "tts/edge", "input": "Câu một.", "response_format": "pcm",
        "voice": "alloy", "speed": 1.0, "stream_format": "audio", "instructions": "",
    });
    let resp = s.post(body).await;
    assert_eq!(resp.headers()["content-type"], "audio/pcm");
    let pcm = resp.bytes().await.unwrap();
    assert_eq!(pcm.len(), 4_800);
    assert_eq!(pcm[..2], wav[44..46]);
}

#[tokio::test]
async fn http_cut_audio_breaks_the_transfer() {
    let s = speech().await;
    let body = json!({"model": "tts", "input": "Câu một. Câu giữ hỏng.", "response_format": "pcm"});
    let resp = s.post(body).await;
    assert_eq!(resp.status(), StatusCode::OK);
    // Fail only now: an earlier failure can close the connection before the headers are sent.
    s.fake.release("Câu giữ hỏng.");
    assert!(resp.bytes().await.is_err());
}

#[tokio::test]
async fn http_errors_use_the_shared_error_body() {
    let s = speech().await;
    let bad = |field: &str, value: Value| {
        let mut body = json!({"model": "tts", "input": "Câu một.", "response_format": "pcm"});
        body[field] = value;
        body
    };
    let long = "a".repeat(4_097);
    for (body, code, param) in [
        (bad("input", json!("")), "invalid_request", "input"),
        (bad("input", json!("...")), "invalid_request", "input"),
        (bad("input", json!(long)), "invalid_request", "input"),
        (bad("model", json!(1)), "invalid_request", "model"),
        (bad("voice", json!("nobody")), "invalid_request", "voice"),
        (bad("speed", json!("fast")), "invalid_request", "speed"),
        (bad("speed", json!(1.5)), "unsupported_parameter", "speed"),
        (
            bad("response_format", json!("mp3")),
            "unsupported_parameter",
            "response_format",
        ),
        (
            bad("response_format", Value::Null),
            "unsupported_parameter",
            "response_format",
        ),
        (
            bad("stream_format", json!("sse")),
            "unsupported_parameter",
            "stream_format",
        ),
        (
            bad("instructions", json!("vui vẻ")),
            "unsupported_parameter",
            "instructions",
        ),
    ] {
        let resp = s.post(body.clone()).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{body}");
        let error: Value = resp.json().await.unwrap();
        assert_eq!(error["error"]["code"], code, "{body}");
        assert_eq!(error["error"]["param"], param, "{body}");
    }
    for model in ["tts/nope", "tts/edge-off", "gpt-4o"] {
        let resp = s.post(bad("model", json!(model))).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{model}");
    }

    // A Voice operation leaves no Background slot, so the first sentence is refused at once.
    let runtime = s.runtime();
    let _voice = runtime.start("Voice giữ.".into()).unwrap();
    let resp = s.post(bad("model", json!("tts"))).await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    s.fake.release("Voice giữ.");
}

#[tokio::test]
async fn models_list_enabled_tts_providers_and_the_default() {
    let s = speech().await;
    let (_, body) = list_models(&s.h, &s.secret).await;
    assert_eq!(model_ids(&body), ["tts", "tts/edge"]);
    let resp = reqwest::Client::new()
        .get(format!("{}/v1/models/tts/edge", s.h.root))
        .bearer_auth(&s.secret)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.json::<Value>().await.unwrap()["id"], "tts/edge");
}

#[tokio::test]
async fn admin_usage_reports_synthesized_characters() {
    let s = speech().await;
    read(s.speak("Câu một.").await.unwrap()).await;
    let body: Value = reqwest::Client::new()
        .get(format!("{}/api/admin/inference-api/usage", s.h.root))
        .bearer_auth(&s.h.web_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(body["usage"]["totals"]["input_characters"], 8);
    assert_eq!(body["usage"]["by_model"][0]["model_id"], "tts/edge");
    assert_eq!(body["usage"]["by_model"][0]["input_characters"], 8);
}
