//! Phân loại ngữ nghĩa của artifact để hiển thị ở Admin; `orchestrator` chỉ lưu mime và role.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskArtifactKind {
    Report,
    Image,
    Video,
    Audio,
    Document,
    Data,
    Other,
}

impl TaskArtifactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Data => "data",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "report" | "reports" | "markdown" => Some(Self::Report),
            "image" | "images" => Some(Self::Image),
            "video" | "videos" => Some(Self::Video),
            "audio" | "tts" => Some(Self::Audio),
            "document" | "documents" | "pdf" => Some(Self::Document),
            "data" | "json" | "csv" => Some(Self::Data),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    pub fn from_mime_and_name(mime_type: &str, name: &str) -> Self {
        let mime = mime_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let name = name.trim().to_ascii_lowercase();
        let ext = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
        if mime.starts_with("image/") {
            return Self::Image;
        }
        if mime.starts_with("video/") {
            return Self::Video;
        }
        if mime.starts_with("audio/") {
            return Self::Audio;
        }
        if matches!(
            mime.as_str(),
            "application/pdf" | "application/epub+zip" | "application/msword"
        ) || mime.starts_with("application/vnd.openxmlformats-officedocument")
        {
            return Self::Document;
        }
        if matches!(
            mime.as_str(),
            "text/markdown" | "text/x-markdown" | "text/html"
        ) {
            return Self::Report;
        }
        if matches!(
            mime.as_str(),
            "application/json"
                | "application/ld+json"
                | "application/x-ndjson"
                | "text/csv"
                | "text/tab-separated-values"
                | "application/xml"
                | "text/xml"
        ) {
            return Self::Data;
        }
        if ext(&[".png", ".jpg", ".jpeg", ".webp", ".svg", ".gif"]) {
            Self::Image
        } else if ext(&[".mp4", ".webm", ".mov", ".mkv", ".avi"]) {
            Self::Video
        } else if ext(&[".wav", ".mp3", ".ogg", ".flac", ".m4a", ".aac", ".opus"]) {
            Self::Audio
        } else if ext(&[".pdf", ".epub"]) {
            Self::Document
        } else if ext(&[".json", ".jsonl", ".csv", ".tsv", ".xml"]) {
            Self::Data
        } else if ext(&[".md", ".markdown", ".txt", ".html"]) || mime == "text/plain" {
            Self::Report
        } else {
            Self::Other
        }
    }
}
