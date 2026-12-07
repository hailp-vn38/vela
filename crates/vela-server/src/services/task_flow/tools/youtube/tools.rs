use std::sync::Arc;

use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde_json::{Value, json};

use super::super::host_new::{host_tool_err, host_tool_outcome};
use super::super::sources::preview::clip_transcript;
use super::environment::{PlaylistVideoEntry, YoutubeCollectorEnv, video_stem};
use super::report::CollectionStatusTool;
use crate::services::task_flow::autoflow::ledger::{ITEM_FAILED, ITEM_NO_TRANSCRIPT};

const READONLY_TRANSCRIPT_MAX_CHARS: usize = 32_000;

/// Xuất cặp `HostTool` `[yt_list_playlist, yt_fetch_transcript]` từ `Arc<YoutubeCollectorEnv>`.
pub fn youtube_host_tools(env: Arc<YoutubeCollectorEnv>) -> Vec<Arc<dyn HostTool>> {
    vec![
        Arc::new(YtListPlaylistTool {
            env: Arc::clone(&env),
        }),
        Arc::new(YtFetchTranscriptTool {
            env: Arc::clone(&env),
        }),
        Arc::new(CollectionStatusTool { env }),
    ]
}

/// Công cụ `yt_list_playlist`: lấy danh sách video từ URL YouTube Playlist bằng `yt-dlp`.
pub struct YtListPlaylistTool {
    pub env: Arc<YoutubeCollectorEnv>,
}

#[async_trait::async_trait]
impl HostTool for YtListPlaylistTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "yt_list_playlist".to_string(),
            description: "List all videos in a YouTube playlist URL using yt-dlp and record them in the collection ledger. Returns `index`, `video_id`, `file_stem`, `status` (new, failed, no_transcript, gave_up, duplicate_of, pending_ingest, already_ingested) and `title`, so the agent can skip videos already in `sources/` and choose a topic folder (`<domain>/<topic>`).".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {
                        "type": "string",
                        "description": "YouTube playlist http(s) URL"
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Thiếu hoặc rỗng: url"))?
            .to_string();

        ctx.progress("Đang lấy danh sách video từ playlist bằng yt-dlp...");

        let raw_list = self.env.fetch_playlist(&url).await?;
        self.env
            .ledger
            .upsert_collection_items(&url, &raw_list)
            .await
            .map_err(|e| host_tool_err("COLLECTION_LEDGER_FAILED", e.to_string()))?;

        let entries: Vec<PlaylistVideoEntry> = raw_list
            .into_iter()
            .enumerate()
            .map(|(i, (id, title))| {
                let stem = video_stem(&title, &id);
                PlaylistVideoEntry {
                    index: i + 1,
                    id,
                    title,
                    stem,
                }
            })
            .collect();

        let report = self.env.collection_report(&url, 0).await?;
        let mut text = report
            .as_ref()
            .map(|r| format!("{}\n", r.summary()))
            .unwrap_or_default();
        for v in &entries {
            let status = report
                .as_ref()
                .and_then(|r| r.statuses.get(&v.id))
                .map(String::as_str)
                .unwrap_or("new");
            text.push_str(&format!(
                "{}. video_id={} file_stem={} status={status} title={}\n",
                v.index, v.id, v.stem, v.title
            ));
        }

        let count = entries.len();
        ctx.progress(&format!("Tìm thấy {count} video trong playlist"));
        *self.env.playlist.lock().unwrap_or_else(|e| e.into_inner()) = (url, entries);
        Ok(host_tool_outcome(
            &ctx,
            text,
            json!({ "video_count": count }),
        ))
    }
}

/// Công cụ `yt_fetch_transcript`: tải phụ đề/transcript của một video YouTube bằng `yt-dlp` ở chế độ chỉ đọc (`ReadOnly`)
/// và lưu tạm vào bộ nhớ đệm của `YoutubeCollectorEnv` (nếu cần lưu vào `sources/`, gọi công cụ hợp nhất `add_to_sources`).
pub struct YtFetchTranscriptTool {
    pub env: Arc<YoutubeCollectorEnv>,
}

#[async_trait::async_trait]
impl HostTool for YtFetchTranscriptTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "yt_fetch_transcript".to_string(),
            description: "Read-only tool: download and return the subtitles/transcript of a YouTube video using yt-dlp for summarization or Q&A. Does NOT write any file to `sources/`. (If the user explicitly asks to save the video into `sources/` or the Wiki, call `add_to_sources` with `video_id`).".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["video_id"],
                "properties": {
                    "video_id": {
                        "type": "string",
                        "description": "YouTube video ID from `yt_list_playlist` or URL"
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional video title from `yt_list_playlist`"
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let video_id = args
            .get("video_id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Thiếu hoặc rỗng: video_id"))?
            .to_string();

        let known_title = self
            .env
            .playlist
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .1
            .iter()
            .find(|entry| entry.id == video_id)
            .map(|entry| entry.title.clone());
        let title = known_title.unwrap_or_else(|| {
            args.get("title")
                .and_then(Value::as_str)
                .unwrap_or(&video_id)
                .to_owned()
        });

        let youtube_url = format!("https://www.youtube.com/watch?v={video_id}");

        ctx.progress(&format!(
            "Đang tải transcript bằng yt-dlp cho video `{video_id}` (chế độ ReadOnly)..."
        ));
        let transcript = match self.env.get_or_fetch_transcript(&video_id).await {
            Ok(transcript) => transcript,
            Err(error) => {
                let status = if error.code == "NO_TRANSCRIPT" {
                    ITEM_NO_TRANSCRIPT
                } else {
                    ITEM_FAILED
                };
                self.env
                    .record_outcome(&video_id, status, None, Some(&error.message))
                    .await;
                return Err(error);
            }
        };

        let char_count = transcript.chars().count();
        let line_count = transcript.lines().count();
        let body = clip_transcript(&transcript, READONLY_TRANSCRIPT_MAX_CHARS);

        ctx.progress(&format!(
            "Đã tải transcript video `{video_id}` ({char_count} ký tự, {line_count} dòng)"
        ));

        let agent_output = format!(
            "VIDEO_ID: {video_id}\n\
             TITLE: {title}\n\
             YOUTUBE_URL: {youtube_url}\n\
             YOUTUBE_MARKDOWN: ![{title}]({youtube_url})\n\
             CONTENT_LENGTH_CHARS: {char_count}\n\
             CONTENT_LINES: {line_count}\n\n\
             === BEGIN TRANSCRIPT ===\n\
             {body}\n\
             === END TRANSCRIPT ==="
        );

        Ok(host_tool_outcome(
            &ctx,
            agent_output,
            json!({
                "video_id": video_id,
                "title": title,
                "youtube_url": youtube_url,
                "chars": char_count,
                "lines": line_count,
                "saved_to_sources": false,
                "autoflow_triggered": false
            }),
        ))
    }
}
