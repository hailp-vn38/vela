use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(super) struct ClientProfile {
    pub(super) name: &'static str,
    pub(super) id: &'static str,
    pub(super) version: &'static str,
    pub(super) user_agent: &'static str,
    pub(super) device_model: &'static str,
    pub(super) os_name: &'static str,
    pub(super) os_version: &'static str,
}

pub(super) const VISIONOS: ClientProfile = ClientProfile {
    name: "VISIONOS",
    id: "101",
    version: "1.02",
    user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
    device_model: "RealityDevice17,1",
    os_name: "visionOS",
    os_version: "26.5.23O471",
};

pub(super) const IOS_PRODUCER: ClientProfile = ClientProfile {
    name: "IOS_PRODUCER",
    id: "92",
    version: "0.147.945",
    user_agent: "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
    device_model: "iPhone16,2",
    os_name: "iPhone",
    os_version: "18.3.2.22D82",
};

pub(super) fn player_body(id: &str, profile: ClientProfile, visitor_data: &str) -> Value {
    json!({
        "context": { "client": {
            "clientName": profile.name,
            "clientVersion": profile.version,
            "deviceMake": "Apple",
            "deviceModel": profile.device_model,
            "userAgent": profile.user_agent,
            "osName": profile.os_name,
            "osVersion": profile.os_version,
            "hl": "en",
            "gl": "VN",
            "visitorData": visitor_data
        }},
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true
    })
}
