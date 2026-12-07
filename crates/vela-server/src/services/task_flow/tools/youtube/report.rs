use std::collections::HashMap;
use std::sync::Arc;

use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde_json::{Value, json};

use super::super::host_new::{host_tool_err, host_tool_outcome};
use super::super::sources::preview::clip_transcript;
use super::environment::YoutubeCollectorEnv;
use crate::services::task_flow::autoflow::ledger::{
    CollectionItemRow, ITEM_DUPLICATE, ITEM_FAILED, ITEM_NO_TRANSCRIPT,
};

const MAX_ITEM_ATTEMPTS: i64 = 3;
const DEFAULT_STATUS_LIMIT: usize = 15;
const MAX_STATUS_LIMIT: usize = 50;

/// Trạng thái playlist trả cho agent: đủ để một session mới biết phải làm tiếp video nào.
pub(super) struct CollectionReport {
    pub(super) total: usize,
    pub(super) in_sources: usize,
    pub(super) duplicates: usize,
    pub(super) no_transcript: usize,
    pub(super) gave_up: usize,
    pub(super) remaining: usize,
    pub(super) next: Vec<CollectionItemRow>,
    pub(super) statuses: HashMap<String, String>,
}

impl CollectionReport {
    pub(super) fn build(
        items: Vec<CollectionItemRow>,
        in_vault: &HashMap<String, bool>,
        limit: usize,
    ) -> Self {
        let mut report = Self {
            total: items.len(),
            in_sources: 0,
            duplicates: 0,
            no_transcript: 0,
            gave_up: 0,
            remaining: 0,
            next: Vec::new(),
            statuses: HashMap::new(),
        };
        for item in items {
            let status = if let Some(pending) = in_vault.get(&item.item_id) {
                report.in_sources += 1;
                if *pending {
                    "pending_ingest"
                } else {
                    "already_ingested"
                }
                .to_string()
            } else if item.status == ITEM_DUPLICATE {
                report.duplicates += 1;
                "duplicate_of".to_string()
            } else if item.status == ITEM_NO_TRANSCRIPT {
                report.no_transcript += 1;
                "no_transcript".to_string()
            } else if item.attempts >= MAX_ITEM_ATTEMPTS {
                report.gave_up += 1;
                format!("gave_up(attempts={})", item.attempts)
            } else {
                report.remaining += 1;
                let label = if item.status == ITEM_FAILED {
                    format!("failed(attempts={})", item.attempts)
                } else {
                    "new".to_string()
                };
                if report.next.len() < limit {
                    report.next.push(item.clone());
                }
                label
            };
            report.statuses.insert(item.item_id, status);
        }
        report
    }

    pub(super) fn summary(&self) -> String {
        format!(
            "TOTAL: {} | IN_SOURCES: {} | DUPLICATE: {} | REMAINING: {} | NO_TRANSCRIPT: {} | GAVE_UP: {}",
            self.total,
            self.in_sources,
            self.duplicates,
            self.remaining,
            self.no_transcript,
            self.gave_up
        )
    }
}

/// Công cụ `collection_status`: đọc sổ theo dõi của playlist, không gọi mạng. Session mới hoặc Task
/// làm lại dùng nó để biết còn video nào, thay vì dựa vào context đã bị nén.
pub(super) struct CollectionStatusTool {
    pub env: Arc<YoutubeCollectorEnv>,
}

#[async_trait::async_trait]
impl HostTool for CollectionStatusTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "collection_status".to_string(),
            description: "Read the collection ledger of a YouTube playlist already listed by `yt_list_playlist`: totals plus the next videos still to process. Makes no network call. Use it to pick the next batch after a restart, in a new session, or when retrying a job.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["playlist_url"],
                "properties": {
                    "playlist_url": {
                        "type": "string",
                        "description": "The same playlist URL passed to `yt_list_playlist`."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "How many remaining videos to return (default 15, max 50)."
                    }
                },
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let url = args
            .get("playlist_url")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", "Thiếu hoặc rỗng: playlist_url"))?;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(DEFAULT_STATUS_LIMIT, |n| n as usize)
            .clamp(1, MAX_STATUS_LIMIT);
        let report = self
            .env
            .collection_report(url, limit)
            .await?
            .ok_or_else(|| {
                host_tool_err(
                    "UNKNOWN_COLLECTION",
                    "Playlist chưa có trong sổ theo dõi; gọi yt_list_playlist trước",
                )
            })?;
        let mut text = format!("{}\nNEXT:\n", report.summary());
        for item in &report.next {
            text.push_str(&format!(
                "{}. video_id={} attempts={} title={}\n",
                item.position, item.item_id, item.attempts, item.title
            ));
            if let Some(error) = &item.last_error {
                text.push_str(&format!("   last_error={}\n", clip_transcript(error, 200)));
            }
        }
        Ok(host_tool_outcome(
            &ctx,
            text,
            json!({
                "total": report.total,
                "in_sources": report.in_sources,
                "duplicates": report.duplicates,
                "remaining": report.remaining,
                "no_transcript": report.no_transcript,
                "gave_up": report.gave_up,
            }),
        ))
    }
}
