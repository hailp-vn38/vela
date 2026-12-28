use super::types::{
    NotificationContent, NotificationInput, NotificationSeverity, NotificationSourceKind,
    NotificationTopic,
};
use crate::database::notifications::DueReminder;
use crate::database::wiki_reviews::{FindingKind, WikiReview};
use crate::services::task_flow::admin_views::flow_id_of;
use crate::services::task_flow::autoflow::review::REVIEWER_AGENT;
use crate::services::task_flow::wiki_agents::is_wiki_task;
use orchestrator::{
    FeedItem, Orchestrator, ScheduleView, Task, TaskEvent, TaskStatus, TaskSubscription,
};
use serde_json::json;
use tokio_util::sync::CancellationToken;

fn excerpt(input: &str, max_chars: usize) -> String {
    let trimmed = input.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    trimmed.chars().take(max_chars).collect()
}

pub fn from_due_device_reminder(due: &DueReminder) -> NotificationInput {
    let body = due.message.trim();
    let title = format!("Nhắc nhở đến hạn: {}", excerpt(body, 80));
    NotificationInput {
        dedup_key: Some(format!(
            "device_reminder_due:{}:{}",
            due.reminder_id, due.due_at_ms
        )),
        content: NotificationContent {
            topic: NotificationTopic::ReminderDue,
            severity: NotificationSeverity::Warning,
            title,
            body: body.to_owned(),
            source_kind: Some(NotificationSourceKind::Schedule),
            source_id: Some(due.reminder_id.clone()),
        },
        metadata: json!({
            "device_row_id": due.device_row_id,
            "device_id": due.device_id,
            "due_at_ms": due.due_at_ms,
            "resource_href": "/devices",
        }),
    }
}

pub fn from_task_reminder_due(schedule: &ScheduleView) -> NotificationInput {
    let run_ts = schedule.last_run_at.unwrap_or(schedule.updated_at);
    let body = schedule
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(schedule.title.as_str());
    NotificationInput {
        dedup_key: Some(format!("task_reminder_due:{}:{run_ts}", schedule.id)),
        content: NotificationContent {
            topic: NotificationTopic::ReminderDue,
            severity: NotificationSeverity::Warning,
            title: format!("Nhắc nhở: {}", excerpt(&schedule.title, 120)),
            body: excerpt(body, 1000),
            source_kind: Some(NotificationSourceKind::Schedule),
            source_id: Some(schedule.id.clone()),
        },
        metadata: json!({
            "schedule_id": schedule.id,
            "resource_href": "/jobs",
        }),
    }
}

pub fn from_task_terminal(task: &Task) -> Option<NotificationInput> {
    match task.status {
        // The auto-flow announces a review itself, and only when a person has to act.
        TaskStatus::Completed if task.agent_id == REVIEWER_AGENT => None,
        TaskStatus::Completed => {
            let summary = task
                .output_preview
                .as_deref()
                .or(task.progress_summary.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Tác vụ đã hoàn tất.");

            let is_wiki_flow = is_wiki_task(task);
            if is_wiki_flow {
                Some(NotificationInput {
                    dedup_key: Some(format!("wiki_task_completed:{}", task.id)),
                    content: NotificationContent {
                        topic: NotificationTopic::WikiReviewRequired,
                        severity: NotificationSeverity::Info,
                        title: format!("Cập nhật Wiki cần xem: {}", excerpt(&task.title, 120)),
                        body: excerpt(summary, 1000),
                        source_kind: Some(NotificationSourceKind::Wiki),
                        source_id: Some(task.id.clone()),
                    },
                    metadata: json!({
                        "task_id": task.id,
                        "related_wiki_links": task.references,
                        "resource_href": "/knowledge",
                    }),
                })
            } else {
                Some(NotificationInput {
                    dedup_key: Some(format!("task_completed:{}", task.id)),
                    content: NotificationContent {
                        topic: NotificationTopic::TaskCompleted,
                        severity: NotificationSeverity::Success,
                        title: format!("Hoàn tất tác vụ: {}", excerpt(&task.title, 120)),
                        body: excerpt(summary, 1000),
                        source_kind: Some(NotificationSourceKind::Job),
                        source_id: Some(task.id.clone()),
                    },
                    metadata: json!({
                        "flow_id": flow_id_of(task),
                        "agent_id": task.agent_id,
                        "resource_href": format!("/jobs/{}", task.id),
                    }),
                })
            }
        }
        TaskStatus::Failed => {
            let err_body = task
                .error_message
                .as_deref()
                .or(task.progress_summary.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Tác vụ kết thúc với lỗi.");
            Some(NotificationInput {
                dedup_key: Some(format!("task_failed:{}:{}", task.id, task.updated_at)),
                content: NotificationContent {
                    topic: NotificationTopic::TaskFailed,
                    severity: NotificationSeverity::Error,
                    title: format!("Tác vụ thất bại: {}", excerpt(&task.title, 120)),
                    body: excerpt(err_body, 1000),
                    source_kind: Some(NotificationSourceKind::Job),
                    source_id: Some(task.id.clone()),
                },
                metadata: json!({
                    "flow_id": flow_id_of(task),
                    "agent_id": task.agent_id,
                    "error_code": task.error_code,
                    "resource_href": format!("/jobs/{}", task.id),
                }),
            })
        }
        _ => None,
    }
}

pub fn from_schedule_triggered(
    schedule: &ScheduleView,
    spawned_task_id: &str,
) -> NotificationInput {
    NotificationInput {
        dedup_key: Some(format!(
            "schedule_triggered:{}:{}",
            schedule.id, spawned_task_id
        )),
        content: NotificationContent {
            topic: NotificationTopic::ScheduleTriggered,
            severity: NotificationSeverity::Info,
            title: format!(
                "Lịch định kỳ đã khởi chạy: {}",
                excerpt(&schedule.title, 120)
            ),
            body: format!(
                "Lịch '{}' đã khởi chạy tác vụ nền #{}.",
                excerpt(&schedule.title, 120),
                spawned_task_id
            ),
            source_kind: Some(NotificationSourceKind::Job),
            source_id: Some(spawned_task_id.to_owned()),
        },
        metadata: json!({
            "schedule_id": schedule.id,
            "spawned_task_id": spawned_task_id,
            "resource_href": format!("/jobs/{spawned_task_id}"),
        }),
    }
}

pub fn from_task_event(event: &TaskEvent) -> Option<NotificationInput> {
    match event {
        TaskEvent::ReminderDue { schedule } => Some(from_task_reminder_due(schedule)),
        TaskEvent::Terminal { task } => from_task_terminal(task),
        TaskEvent::ScheduleTriggered {
            schedule,
            spawned_task_id,
        } => Some(from_schedule_triggered(schedule, spawned_task_id)),
        _ => None,
    }
}

/// Publishes the notification of every Task event until shutdown.
pub(crate) async fn forward_task_events(
    orchestrator: &Orchestrator,
    mut events: TaskSubscription,
    hub: &super::NotificationHub,
    stopping: CancellationToken,
) {
    loop {
        let item = tokio::select! {
            biased;
            () = stopping.cancelled() => return,
            item = events.recv() => item,
        };
        match item {
            Some(FeedItem::Task(event)) => {
                if let Some(input) = from_task_event(&event) {
                    let _ = hub.publish(input).await;
                }
            }
            Some(FeedItem::Event(_)) => {}
            // A lagging subscription ends here, so a new one has to take over.
            Some(FeedItem::ResyncRequired) => {
                events = orchestrator.tasks().subscribe_all();
                tracing::warn!(
                    event = "task_feed_resync_required",
                    "Task feed subscriber lagged; some notifications were lost, resubscribed"
                );
            }
            None => return,
        }
    }
}

/// A review the auto-flow could not settle on its own.
pub(crate) fn from_wiki_review_attention(review: &WikiReview) -> NotificationInput {
    const LISTED: usize = 5;
    let source = &review.source_rel_path;
    let body = if review.findings.is_empty() {
        "Agent review không nộp được kết quả, nên nguồn này chưa được kiểm tra.".to_owned()
    } else {
        let mut lines = vec![format!(
            "Đã tự sửa một lần nhưng vẫn còn {} lỗi:",
            review.findings.len()
        )];
        lines.extend(review.findings.iter().take(LISTED).map(|finding| {
            let kind = match finding.kind {
                FindingKind::Missing => "Thiếu",
                FindingKind::Wrong => "Sai",
                FindingKind::Misplaced => "Nhầm trang",
                FindingKind::Contradiction => "Mâu thuẫn",
            };
            format!(
                "- {kind} ({}): {}",
                finding.page,
                excerpt(&finding.detail, 140)
            )
        }));
        lines.join("\n")
    };
    NotificationInput {
        dedup_key: Some(format!("wiki_review:{source}:{}", review.updated_at_ms)),
        content: NotificationContent {
            topic: NotificationTopic::WikiReviewRequired,
            severity: NotificationSeverity::Warning,
            title: format!("Wiki cần bạn xem lại: {}", excerpt(source, 120)),
            body: excerpt(&body, 1000),
            source_kind: Some(NotificationSourceKind::Wiki),
            source_id: Some(source.clone()),
        },
        metadata: json!({
            "source_rel_path": source,
            "resource_href": "/knowledge/settings",
        }),
    }
}

pub fn from_wiki_lint_attention(
    issue_count: usize,
    fingerprint: &str,
    summary: &str,
) -> NotificationInput {
    NotificationInput {
        dedup_key: Some(format!("wiki_lint:{fingerprint}")),
        content: NotificationContent {
            topic: NotificationTopic::WikiReviewRequired,
            severity: NotificationSeverity::Warning,
            title: format!("Kho tri thức Wiki có {issue_count} mục cần rà soát"),
            body: excerpt(summary, 1000),
            source_kind: Some(NotificationSourceKind::Wiki),
            source_id: Some(fingerprint.to_owned()),
        },
        metadata: json!({
            "issue_count": issue_count,
            "resource_href": "/knowledge",
        }),
    }
}

pub fn from_system_change_request(
    request_id: &str,
    tool_name: &str,
    summary: &str,
) -> NotificationInput {
    NotificationInput {
        dedup_key: Some(format!("system_change_request:{request_id}")),
        content: NotificationContent {
            topic: NotificationTopic::SystemChangeRequest,
            severity: NotificationSeverity::Warning,
            title: format!("Yêu cầu duyệt thay đổi hệ thống ({tool_name})"),
            body: excerpt(summary, 1000),
            source_kind: Some(NotificationSourceKind::System),
            source_id: Some(request_id.to_owned()),
        },
        metadata: json!({
            "tool": tool_name,
            "resource_href": "/system",
        }),
    }
}
