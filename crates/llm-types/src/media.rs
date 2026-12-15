use crate::error::LlmError;

/// Ảnh đầu vào đã được xác thực MIME và giải mã thành byte nguyên bản.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReferenceImage {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

impl ReferenceImage {
    /// Chuẩn hóa MIME từ magic bytes (`image/png`, `image/jpeg`, `image/webp`, `image/gif`).
    pub fn from_bytes(bytes: Vec<u8>, fallback_mime: &str) -> Result<Self, LlmError> {
        if bytes.is_empty() {
            return Err(LlmError::Rejected);
        }
        let mime = sniff_media_mime_type(&bytes, fallback_mime);
        if !mime.starts_with("image/") {
            return Err(LlmError::Rejected);
        }
        Ok(Self {
            bytes,
            mime_type: mime.to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LlmDiagnosticMedia {
    pub mime_type: String,
    pub data_url: String,
}

pub(crate) fn sniff_media_mime_type<'a>(bytes: &[u8], fallback: &'a str) -> &'a str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        "audio/wav"
    } else if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        "video/mp4"
    } else {
        fallback
    }
}

/// Individual binary media part returned by a multi-clip/multi-asset LLM media operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPart {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}
