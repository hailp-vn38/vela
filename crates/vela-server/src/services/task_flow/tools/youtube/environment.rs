use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use orchestrator::ToolError;
use serde_json::json;
use wiki::{SourceMatch, Wiki, WriteTopicSource, slugify};

use super::super::host_new::host_tool_err;
use super::super::sources::{
    OnSourceSaved,
    identity::{
        CONTENT_HASH_KEY, ExistingReason, SaveSourceOutcome, VIDEO_ID_KEY, content_sha256,
        sanitize_topic_folder, scoped_path, split_scoped_path, stem_free_of_collision,
    },
};
use crate::services::task_flow::autoflow::ledger::{
    CollectionLedger, ITEM_DUPLICATE, ITEM_FAILED, ITEM_NO_TRANSCRIPT, ITEM_SAVED,
};

use super::process::valid_video_id;
use super::report::CollectionReport;

/// Giới hạn ký tự cho bản xem trước ngắn khi lưu transcript vào `sources/`.
const COLLECTOR_PREVIEW_CHARS: usize = 600;

/// Thời gian tối đa của một lệnh `yt-dlp`. Một lần tải transcript chạy tối đa 2 lệnh, nên luôn kết
/// thúc trước `tool_timeout` (300s) của `add_to_sources`: lỗi rõ ràng, không thành "outcome unknown".
const YTDLP_COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// Thông tin một video trong YouTube Playlist đã được liệt kê hoặc tải phụ đề.
#[derive(Clone, Debug)]
pub struct PlaylistVideoEntry {
    pub index: usize,
    pub id: String,
    pub title: String,
    pub stem: String,
}

/// Môi trường trạng thái dùng chung giữa `YtListPlaylistTool`, `YtFetchTranscriptTool` và `AddToSourcesTool`.
pub struct YoutubeCollectorEnv {
    pub engine: Wiki,
    pub on_source_saved: OnSourceSaved,
    pub work_dir: PathBuf,
    pub langs: String,
    pub(super) playlist: Mutex<(String, Vec<PlaylistVideoEntry>)>,
    pub transcripts: Mutex<HashMap<String, String>>,
    pub(super) ytdlp_bin: PathBuf,
    pub(super) ytdlp_timeout: Duration,
    pub(super) ledger: CollectionLedger,
}

pub(super) fn video_stem(title: &str, video_id: &str) -> String {
    format!("{}-{video_id}", slugify(title, 36))
}

impl YoutubeCollectorEnv {
    /// Khởi tạo `YoutubeCollectorEnv` với ngôn ngữ phụ đề mặc định `"en,vi"` và không giới hạn số lượng video.
    pub fn new(
        engine: Wiki,
        on_source_saved: OnSourceSaved,
        work_dir: impl Into<PathBuf>,
        ledger: CollectionLedger,
    ) -> Self {
        Self {
            engine,
            on_source_saved,
            work_dir: work_dir.into(),
            langs: "en,vi".to_string(),
            playlist: Mutex::new((String::new(), Vec::new())),
            transcripts: Mutex::new(HashMap::new()),
            ytdlp_bin: PathBuf::from("yt-dlp"),
            ytdlp_timeout: YTDLP_COMMAND_TIMEOUT,
            ledger,
        }
    }

    /// Chọn chương trình `yt-dlp` và thời gian tối đa của mỗi lệnh.
    #[cfg(test)]
    pub(crate) fn with_ytdlp(mut self, bin: impl Into<PathBuf>, timeout: Duration) -> Self {
        self.ytdlp_bin = bin.into();
        self.ytdlp_timeout = timeout;
        self
    }

    pub(super) async fn record_outcome(
        &self,
        video_id: &str,
        status: &str,
        source_path: Option<&str>,
        error: Option<&str>,
    ) {
        if let Err(e) = self
            .ledger
            .record_collection_outcome(video_id, status, source_path, error)
            .await
        {
            tracing::warn!("could not record collection outcome for {video_id}: {e}");
        }
    }

    /// Tải (hoặc lấy từ bộ nhớ đệm) transcript cho `video_id`.
    pub async fn get_or_fetch_transcript(&self, video_id: &str) -> Result<String, ToolError> {
        if !valid_video_id(video_id) {
            return Err(host_tool_err("INVALID_ARGUMENT", "video_id không hợp lệ"));
        }
        if let Some(cached) = self
            .transcripts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(video_id)
            .cloned()
        {
            return Ok(cached);
        }
        let transcript = self.fetch_transcript(video_id).await?;
        self.transcripts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(video_id.to_string(), transcript.clone());
        Ok(transcript)
    }

    pub(crate) async fn prepare_video_ingest(
        &self,
        video_id: &str,
        ingest_to_wiki: Option<bool>,
    ) -> Result<bool, ToolError> {
        if !valid_video_id(video_id) {
            return Err(host_tool_err("INVALID_ARGUMENT", "video_id không hợp lệ"));
        }
        let result = match ingest_to_wiki {
            Some(true) => self.ledger.resume_for_video(video_id).await.map(|()| true),
            Some(false) => self.ledger.defer_for_video(video_id).await.map(|()| false),
            None => self
                .ledger
                .is_deferred(video_id)
                .await
                .map(|deferred| !deferred),
        };
        result.map_err(|e| host_tool_err("COLLECTION_LEDGER_FAILED", e.to_string()))
    }

    pub(super) async fn record_deferred_path(
        &self,
        video_id: &str,
        path: &str,
        notify_autoflow: bool,
    ) -> Result<(), ToolError> {
        if !notify_autoflow {
            self.ledger
                .record_deferred_source_path(video_id, path)
                .await
                .map_err(|e| host_tool_err("COLLECTION_LEDGER_FAILED", e.to_string()))?;
        }
        Ok(())
    }

    /// Save a transcript while optionally suppressing the Auto-Flow wake. Callers that suppress
    /// the wake must persist a durable deferred-ingest record before this source becomes visible.
    #[allow(clippy::too_many_arguments)]
    pub async fn save_video_to_sources_with_autoflow(
        &self,
        video_id: &str,
        raw_topic_folder: &str,
        custom_title: Option<&str>,
        custom_stem: Option<&str>,
        tags: Vec<String>,
        force: bool,
        notify_autoflow: bool,
    ) -> Result<SaveSourceOutcome, ToolError> {
        let known_source = self.find_source(VIDEO_ID_KEY, video_id)?;
        if let (false, Some(found)) = (force, known_source.clone()) {
            self.record_deferred_path(video_id, &found.path, notify_autoflow)
                .await?;
            self.record_outcome(video_id, ITEM_SAVED, Some(scoped_path(&found.path)), None)
                .await;
            return Ok(SaveSourceOutcome::Existing {
                found,
                reason: ExistingReason::SameIdentity,
            });
        }

        let known_entry = {
            let (url, videos) = &*self.playlist.lock().unwrap_or_else(|e| e.into_inner());
            videos
                .iter()
                .find(|entry| entry.id == video_id)
                .map(|entry| (entry.title.clone(), url.clone(), entry.index))
        };
        // Sau restart danh sách trong RAM mất, sổ theo dõi vẫn còn tiêu đề và playlist.
        let ledger_entry = self
            .ledger
            .collection_item_identity(video_id)
            .await
            .map_err(|e| host_tool_err("COLLECTION_LEDGER_FAILED", e.to_string()))?;
        let (known_title, playlist_url, idx) = match (known_entry, ledger_entry) {
            (Some((title, url, position)), _) => (Some(title), url, position),
            (None, Some((title, playlist, position))) => (
                Some(title),
                playlist,
                usize::try_from(position).unwrap_or(0),
            ),
            (None, None) => (None, String::new(), 0),
        };
        let title = custom_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or(known_title)
            .unwrap_or_else(|| video_id.to_string());

        // Chỉ lần lưu mới tính vào sổ: đọc transcript để tóm tắt không phải là bước thu thập.
        let transcript = match self.get_or_fetch_transcript(video_id).await {
            Ok(transcript) => transcript,
            Err(error) => {
                let status = if error.code == "NO_TRANSCRIPT" {
                    ITEM_NO_TRANSCRIPT
                } else {
                    ITEM_FAILED
                };
                self.record_outcome(video_id, status, None, Some(&error.message))
                    .await;
                return Err(error);
            }
        };
        let content_hash = content_sha256(&transcript);
        if !force {
            if let Some(found) = self.find_source(CONTENT_HASH_KEY, &content_hash)? {
                self.record_deferred_path(video_id, &found.path, notify_autoflow)
                    .await?;
                self.record_outcome(
                    video_id,
                    ITEM_DUPLICATE,
                    Some(scoped_path(&found.path)),
                    None,
                )
                .await;
                return Ok(SaveSourceOutcome::Existing {
                    found,
                    reason: ExistingReason::SameContent,
                });
            }
        }

        let (topic_folder, stem) = match known_source.as_ref().filter(|_| force) {
            // Làm lại giữ nguyên đường dẫn cũ để Auto-Flow gộp vào trang wiki hiện có.
            Some(found) => split_scoped_path(scoped_path(&found.path)),
            None => {
                let topic_folder = sanitize_topic_folder(raw_topic_folder);
                let requested = custom_stem
                    .map(|s| slugify(s, 64))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| video_stem(&title, video_id));
                let stem = stem_free_of_collision(
                    &self.engine,
                    &topic_folder,
                    &requested,
                    (VIDEO_ID_KEY, video_id),
                    video_id,
                );
                (topic_folder, stem)
            }
        };

        self.record_deferred_path(
            video_id,
            &format!("sources/{topic_folder}/{stem}.md"),
            notify_autoflow,
        )
        .await?;

        let youtube_url = format!("https://www.youtube.com/watch?v={video_id}");
        let youtube_embed_md = format!("![{title}]({youtube_url})");

        let written = self
            .engine
            .files()
            .write_topic_source(WriteTopicSource {
                topic_folder,
                file_stem: Some(stem),
                title,
                raw_body: transcript,
                body_heading: Some("Raw Transcript".to_string()),
                tags,
                extra_frontmatter: vec![
                    (VIDEO_ID_KEY.to_string(), json!(video_id)),
                    (CONTENT_HASH_KEY.to_string(), json!(content_hash)),
                    ("youtube_url".to_string(), json!(youtube_url)),
                    ("playlist_url".to_string(), json!(playlist_url)),
                    ("playlist_index".to_string(), json!(idx)),
                ],
                header_bullets: vec![
                    ("YouTube URL".to_string(), youtube_embed_md),
                    ("Playlist URL".to_string(), format!("<{playlist_url}>")),
                    ("Video ID".to_string(), format!("`{video_id}`")),
                    ("Thứ tự trong Playlist".to_string(), format!("#{idx}")),
                ],
                preview_chars: Some(COLLECTOR_PREVIEW_CHARS),
            })
            .map_err(|e| host_tool_err("WIKI_SOURCE_WRITE_FAILED", e.to_string()))?;

        self.record_outcome(video_id, ITEM_SAVED, Some(scoped_path(&written.path)), None)
            .await;

        if notify_autoflow {
            (self.on_source_saved)(&written.path);
        }
        Ok(SaveSourceOutcome::Written(Box::new(written)))
    }

    pub(super) fn find_source(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<SourceMatch>, ToolError> {
        self.engine
            .maintain()
            .find_source_by_frontmatter(key, value)
            .map_err(|e| host_tool_err("WIKI_SOURCE_LOOKUP_FAILED", e.to_string()))
    }

    /// Tóm tắt playlist và các video cần làm tiếp, lấy `sources/` làm sự thật cho video đã lưu.
    pub(super) async fn collection_report(
        &self,
        collection_key: &str,
        limit: usize,
    ) -> Result<Option<CollectionReport>, ToolError> {
        let items = self
            .ledger
            .list_collection_items(collection_key)
            .await
            .map_err(|e| host_tool_err("COLLECTION_LEDGER_FAILED", e.to_string()))?;
        if items.is_empty() {
            return Ok(None);
        }
        let maintain = self.engine.maintain();
        let pairs = maintain
            .sources_by_frontmatter(VIDEO_ID_KEY)
            .map_err(|e| host_tool_err("WIKI_SOURCE_LOOKUP_FAILED", e.to_string()))?;
        let lint = maintain
            .lint()
            .map_err(|e| host_tool_err("WIKI_SOURCE_LOOKUP_FAILED", e.to_string()))?;
        let mut in_vault = HashMap::new();
        for (path, id) in pairs {
            in_vault
                .entry(id)
                .or_insert_with(|| lint.is_source_pending(&path));
        }
        Ok(Some(CollectionReport::build(items, &in_vault, limit)))
    }
}
