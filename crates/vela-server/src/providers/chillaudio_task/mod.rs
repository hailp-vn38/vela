//! HTTP common-task client shared by the ChillAudio task TTS and ASR adapters.
//!
//! A request creates a server task, polls it until it completes, then reads the artifact.
//! The client needs no credential: it presents a desktop-editor device identity and signs
//! each request the way that editor does.

mod signing;
mod upload;
pub(crate) mod voices;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use serde_json::{Value, json};

use crate::providers::capabilities::LanguageOption;

use signing::{md5_hex, payload_sign, request_sign};
pub(crate) use voices::TaskVoice;

const BASE_URL: &str = "https://editor-api-sg.capcutapi.com";
const APP_ID: &str = "359289";
const APP_VERSION: &str = "8.7.0";
const CHANNEL: &str = "capcutpc_google";
const DEVICE_MODEL: &str = "MacBookPro17,4";
const USER_AGENT: &str = "Cronet/TTNetVersion:1d7cc3b1 2025-07-16 QuicVersion:52c2b40d 2025-04-03";
const POLL_INTERVAL: Duration = Duration::from_millis(250);
const TTS_KEY: &str = "sami_text_to_speech";
const ASR_KEY: &str = "cc_audio_subtitle_asr";

/// Languages of the voice catalog, also offered for recognition.
pub(crate) const LANGUAGES: &[LanguageOption] = &[
    LanguageOption {
        id: "vi-VN",
        name: "Vietnamese",
    },
    LanguageOption {
        id: "en-US",
        name: "English (United States)",
    },
    LanguageOption {
        id: "zh-CN",
        name: "Chinese (Mandarin)",
    },
    LanguageOption {
        id: "ja-JP",
        name: "Japanese",
    },
    LanguageOption {
        id: "th-TH",
        name: "Thai",
    },
    LanguageOption {
        id: "id-ID",
        name: "Indonesian",
    },
    LanguageOption {
        id: "es-ES",
        name: "Spanish (Spain)",
    },
    LanguageOption {
        id: "pt-BR",
        name: "Portuguese (Brazil)",
    },
    LanguageOption {
        id: "fr-FR",
        name: "French (France)",
    },
    LanguageOption {
        id: "de-DE",
        name: "German (Germany)",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskError {
    Connection,
    Rejected,
    InvalidResponse,
    Timeout,
    Cancelled,
}

/// One recognized sentence with its offsets inside the uploaded audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Utterance {
    pub(crate) text: String,
    pub(crate) start_ms: u64,
    pub(crate) end_ms: u64,
}

pub(crate) struct TaskClient {
    http: reqwest::Client,
    device_id: String,
    timeout: Duration,
}

impl TaskClient {
    pub(crate) fn new(timeout: Duration) -> Result<Self, TaskError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| TaskError::Connection)?;
        // A 20-digit identity, regenerated for every client like the desktop editor's first run.
        let device_id =
            (uuid::Uuid::new_v4().as_u128() % (9 * 10u128.pow(19)) + 10u128.pow(19)).to_string();
        Ok(Self {
            http,
            device_id,
            timeout,
        })
    }

    /// Synthesizes `text` and returns the MP3 artifact.
    pub(crate) async fn synthesize(
        &self,
        text: &str,
        voice: &TaskVoice,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, TaskError> {
        self.bounded(async {
            let ssml = tts_ssml(text, voice);
            let extra_info = r#"{"benefit_info":{}}"#;
            let babi = babi("editor-feature-text_to_speech", "text_to_speech");
            let payload = json!({
                "audio_format": "mp3",
                "babi_param": babi.to_string(),
                "credit_disable": false,
                "extra_info": extra_info,
                "need_merge_voice": false,
                "need_subtitle_timestamp": false,
                "scene": "text_to_speech",
                "sign": payload_sign(&ssml, extra_info, &self.device_id, APP_ID)
                    .map_err(|_| TaskError::InvalidResponse)?,
                "ssml": ssml,
            });
            let task = self
                .create(TTS_KEY, "text_to_speech", &babi, payload, true)
                .await?;
            let payload = self.poll(TTS_KEY, &task, true, cancelled).await?;
            let url = payload["audio_subtitles"][0]
                .as_object()
                .and_then(|artifact| {
                    ["speech_url", "audio_url", "url"]
                        .iter()
                        .find_map(|key| artifact.get(*key)?.as_str())
                })
                .filter(|url| !url.is_empty())
                .ok_or(TaskError::InvalidResponse)?;
            let response = self
                .http
                .get(url)
                .send()
                .await
                .map_err(|_| TaskError::Connection)?;
            if !response.status().is_success() {
                return Err(TaskError::Rejected);
            }
            let bytes = response.bytes().await.map_err(|_| TaskError::Connection)?;
            if bytes.is_empty() {
                return Err(TaskError::InvalidResponse);
            }
            Ok(bytes.to_vec())
        })
        .await
    }

    /// Uploads an audio file and returns its recognized sentences.
    pub(crate) async fn transcribe(
        &self,
        audio: Vec<u8>,
        duration_ms: u64,
        language: &str,
    ) -> Result<Vec<Utterance>, TaskError> {
        self.bounded(async {
            let media = self.upload(audio).await?;
            let duration = media.duration_ms.unwrap_or(duration_ms);
            let babi = babi(
                "editor-elements-captions-subtitle_recognition",
                "subtitle_recognition",
            );
            let payload = json!({"cap_json": {
                "adjust_endtime": 200,
                "audio": media.vid,
                "audio_type": "vid",
                "caption_type": 0,
                "client_request_id": uuid::Uuid::new_v4().to_string(),
                "duration": duration,
                "enable_cache": true,
                "enter_from": "asr",
                "language": language,
                "max_lines": 1,
                "md5": media.md5,
                "pack_options": {"need_attribute": true},
                "songs_info": [{"end_time": duration as f64 - 10.334, "id": "", "start_time": 0}],
                "translation_language": language,
                "use_translation": false,
                "words_per_line": 15,
            }});
            let task = self.create(ASR_KEY, "asr", &babi, payload, false).await?;
            let never = AtomicBool::new(false);
            let payload = self.poll(ASR_KEY, &task, false, &never).await?;
            parse_utterances(&payload)
        })
        .await
    }

    async fn bounded<T>(
        &self,
        operation: impl Future<Output = Result<T, TaskError>>,
    ) -> Result<T, TaskError> {
        tokio::time::timeout(self.timeout, operation)
            .await
            .map_err(|_| TaskError::Timeout)?
    }

    async fn create(
        &self,
        req_key: &str,
        enter_from: &str,
        babi: &Value,
        payload: Value,
        app_headers: bool,
    ) -> Result<CreatedTask, TaskError> {
        let bind_id = uuid::Uuid::new_v4().to_string();
        let body = json!({
            "bind_id": bind_id,
            "can_queue": true,
            "enter_from": enter_from,
            "tasks": [{
                "context": uuid::Uuid::new_v4().to_string(),
                "payload": payload.to_string(),
                "req_key": req_key,
                "task_version": "v3",
            }],
        });
        let response = self
            .post(
                "/lv/v1/common_task/new",
                self.common_query(Some(babi), true),
                &body,
                app_headers,
            )
            .await?;
        let data = &response["data"];
        let task = &data["tasks"][0];
        let field = |key: &str| task[key].as_str().map(str::to_owned);
        Ok(CreatedTask {
            id: field("id").ok_or(TaskError::InvalidResponse)?,
            token: field("token").ok_or(TaskError::InvalidResponse)?,
            bind_id: field("bind_id")
                .or_else(|| data["bind_id"].as_str().map(str::to_owned))
                .unwrap_or_default(),
        })
    }

    /// Polls a task until it succeeds and returns its decoded result payload.
    async fn poll(
        &self,
        req_key: &str,
        task: &CreatedTask,
        app_headers: bool,
        cancelled: &AtomicBool,
    ) -> Result<Value, TaskError> {
        let body = json!({"tasks": [{
            "bind_id": task.bind_id,
            "id": task.id,
            "req_key": req_key,
            "task_version": "v3",
            "token": task.token,
        }]});
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(TaskError::Cancelled);
            }
            let response = self
                .post(
                    "/lv/v1/common_task/query",
                    self.common_query(None, false),
                    &body,
                    app_headers,
                )
                .await?;
            let result = &response["data"]["tasks"][0];
            let status = result["status"].as_str().unwrap_or_default();
            match status.to_ascii_lowercase().as_str() {
                "success" | "succeed" | "succeeded" | "completed" | "done" => {
                    return match &result["payload"] {
                        Value::String(raw) => {
                            serde_json::from_str(raw).map_err(|_| TaskError::InvalidResponse)
                        }
                        Value::Object(_) => Ok(result["payload"].clone()),
                        _ => Err(TaskError::InvalidResponse),
                    };
                }
                "failed" | "failure" | "error" => return Err(TaskError::Rejected),
                _ => tokio::time::sleep(POLL_INTERVAL).await,
            }
        }
    }

    async fn post(
        &self,
        path: &str,
        query: Vec<(&'static str, String)>,
        body: &Value,
        app_headers: bool,
    ) -> Result<Value, TaskError> {
        let body = body.to_string();
        let url = format!("{BASE_URL}{path}?{}", form_encode(&query));
        let now = unix_seconds().to_string();
        let trace = uuid::Uuid::new_v4().simple().to_string();
        let mut request = self
            .http
            .post(url)
            .header("content-type", "application/json")
            .header("appvr", APP_VERSION)
            .header("ch", CHANNEL)
            .header("device-time", &now)
            .header("lan", "vi-VN")
            .header("loc", "VN")
            .header("pf", "3")
            .header("sign-ver", "1")
            .header("tdid", &self.device_id)
            .header("x-ss-stub", md5_hex(body.as_bytes()))
            .header("x-ss-dp", APP_ID)
            .header("x-khronos", &now)
            .header("x-tt-trace-id", format!("00-{trace}-{}-01", &trace[..16]))
            .header("user-agent", USER_AGENT)
            .header("store-country-code", "vn")
            .header("store-country-code-src", "did")
            .header("is-dispatch-us-ttp", "0")
            .header("is-app-region-us-ttp", "0")
            .header(
                "sign",
                request_sign(path, APP_VERSION, &now, &self.device_id),
            );
        if app_headers {
            request = request
                .header("app-sdk-version", APP_VERSION)
                .header("appid", APP_ID);
        }
        let response = request
            .body(body)
            .send()
            .await
            .map_err(|_| TaskError::Connection)?;
        checked_json(response).await
    }

    fn common_query(&self, babi: Option<&Value>, region: bool) -> Vec<(&'static str, String)> {
        let mut query = vec![
            ("app_name", "CapCut".to_owned()),
            ("device_type", DEVICE_MODEL.to_owned()),
            ("os_version", "15.7.4".to_owned()),
            ("channel", CHANNEL.to_owned()),
            ("version_name", APP_VERSION.to_owned()),
            ("device_brand", DEVICE_MODEL.to_owned()),
            ("device_id", self.device_id.clone()),
            ("iid", self.device_id.clone()),
            ("version_code", APP_VERSION.to_owned()),
            ("device_platform", "mac".to_owned()),
            ("aid", APP_ID.to_owned()),
        ];
        if region {
            query.push(("region", "VN".to_owned()));
        }
        if let Some(babi) = babi {
            query.push(("babi_param", babi.to_string()));
        }
        query
    }
}

struct CreatedTask {
    id: String,
    token: String,
    bind_id: String,
}

/// Rejects HTTP errors and application errors (`ret` other than zero) carried in HTTP 200.
async fn checked_json(response: reqwest::Response) -> Result<Value, TaskError> {
    let status = response.status();
    let value: Value = response
        .json()
        .await
        .map_err(|_| TaskError::InvalidResponse)?;
    if !status.is_success() {
        return Err(TaskError::Rejected);
    }
    match value.get("ret") {
        None | Some(Value::Null) => Ok(value),
        Some(Value::Number(ret)) if ret.as_i64() == Some(0) => Ok(value),
        Some(Value::String(ret)) if ret.is_empty() || ret == "0" => Ok(value),
        Some(_) => Err(TaskError::Rejected),
    }
}

fn babi(detail: &str, feature: &str) -> Value {
    json!({
        "feature_entrance": "editor",
        "feature_entrance_detail": detail,
        "feature_key": feature,
        "scenario": "video_editor",
    })
}

fn tts_ssml(text: &str, voice: &TaskVoice) -> String {
    format!(
        concat!(
            "<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" xml:lang=\"en-US\">\n",
            "    <voice name=\"{}\" mock_tone_info=\"\" platform=\"sami\" resource_id=\"{}\" emotion=\"\" ",
            "emotion_scale=\"0\" style=\"\" role=\"\" moyin_emotion=\"\" is_clone_tone=\"false\" ",
            "need_subtitle_timestamp=\"false\">\n",
            "        <prosody rate=\"1.0\">{}</prosody>\n",
            "    </voice>\n",
            "</speak>"
        ),
        escape_xml(voice.id),
        escape_xml(voice.resource_id),
        escape_xml(text)
    )
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn parse_utterances(payload: &Value) -> Result<Vec<Utterance>, TaskError> {
    let Some(items) = payload.get("utterances") else {
        return Ok(Vec::new());
    };
    let items = items.as_array().ok_or(TaskError::InvalidResponse)?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let text = item["text"].as_str()?.trim();
            (!text.is_empty()).then(|| Utterance {
                text: text.to_owned(),
                start_ms: item["start_time"].as_u64().unwrap_or(0),
                end_ms: item["end_time"].as_u64().unwrap_or(0),
            })
        })
        .collect())
}

fn form_encode<V: AsRef<str>>(query: &[(&str, V)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query.iter().map(|(key, value)| (*key, value.as_ref())))
        .finish()
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssml_escapes_text_and_names_the_voice_resource() {
        let voice = voices::find("BV421_vivn_streaming").unwrap();
        let ssml = tts_ssml("A & <b>", voice);
        assert!(ssml.contains(r#"<voice name="BV421_vivn_streaming""#));
        assert!(ssml.contains(&format!(r#"resource_id="{}""#, voice.resource_id)));
        assert!(ssml.contains("<prosody rate=\"1.0\">A &amp; &lt;b&gt;</prosody>"));
    }

    #[test]
    fn utterances_skip_blank_text() {
        let payload = json!({"utterances": [
            {"text": " Xin chào ", "start_time": 10, "end_time": 900},
            {"text": "", "start_time": 900, "end_time": 950},
        ]});
        assert_eq!(
            parse_utterances(&payload).unwrap(),
            vec![Utterance {
                text: "Xin chào".into(),
                start_ms: 10,
                end_ms: 900
            }]
        );
        assert_eq!(parse_utterances(&json!({})).unwrap(), Vec::new());
    }

    /// Round trip against the live service: synthesize Vietnamese speech, then recognize it.
    #[tokio::test]
    #[ignore = "calls the live ChillAudio task service"]
    async fn live_round_trip() {
        let client = TaskClient::new(Duration::from_secs(60)).unwrap();
        let voice = voices::find("BV421_vivn_streaming").unwrap();
        let started = std::time::Instant::now();
        let mp3 = client
            .synthesize("Xin chào các bạn", voice, &AtomicBool::new(false))
            .await
            .unwrap();
        eprintln!("tts: {} bytes in {:?}", mp3.len(), started.elapsed());
        let started = std::time::Instant::now();
        let utterances = client.transcribe(mp3, 2_000, "vi-VN").await.unwrap();
        eprintln!("asr: {utterances:?} in {:?}", started.elapsed());
        assert!(!utterances.is_empty());
    }
}
