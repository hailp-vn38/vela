use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ServerHello<'a> {
    #[serde(rename = "type")]
    pub message_type: &'static str,
    pub transport: &'static str,
    pub session_id: &'a str,
    pub audio_params: ServerAudioParams,
}

#[derive(Debug, Serialize)]
pub struct ServerAudioParams {
    pub format: &'static str,
    pub sample_rate: u32,
    pub channels: u8,
    pub frame_duration: u16,
}

impl<'a> ServerHello<'a> {
    pub fn v1(session_id: &'a str) -> Self {
        Self {
            message_type: "hello",
            transport: "websocket",
            session_id,
            audio_params: ServerAudioParams {
                format: "opus",
                sample_rate: 24_000,
                channels: 1,
                frame_duration: 60,
            },
        }
    }
}

#[derive(Debug, Serialize)]
pub struct OtaResponse {
    pub server_time: ServerTime,
    pub firmware: Firmware,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub websocket: Option<OtaWebsocket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation: Option<OtaActivation>,
    /// Device Push Channel credentials; never named `mqtt`, which firmware reads as a voice transport.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<crate::services::device_push::PushCredentials>,
}

#[derive(Debug, Serialize)]
pub struct ServerTime {
    pub timestamp: i64,
    pub timezone_offset: i16,
}
/// The release a Device should install; empty strings when there is none.
#[derive(Debug, Default, Serialize)]
pub struct Firmware {
    pub version: String,
    /// The ESP32 application image. The panel reads `files` instead.
    pub url: String,
    /// The number 1 makes ESP32 firmware install without comparing versions; `true` does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FirmwareFile>,
}
#[derive(Debug, Serialize)]
pub struct FirmwareFile {
    pub kind: &'static str,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}
#[derive(Debug, Serialize)]
pub struct OtaWebsocket {
    pub url: String,
    pub token: String,
}
#[derive(Debug, Serialize)]
pub struct OtaActivation {
    pub code: String,
    pub message: &'static str,
    pub challenge: String,
    pub timeout_ms: u64,
}
