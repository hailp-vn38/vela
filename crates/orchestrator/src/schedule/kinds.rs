//! Enumerations stored as text columns of `schedules`.
use serde::{Deserialize, Serialize};

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ScheduleActionKind {
        /// Only emits a reminder event.
        NotifyOnly => "notify_only",
        /// Creates a Task when due.
        SpawnTask => "spawn_task",
    } default NotifyOnly
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ScheduleKind { Once => "once", Cron => "cron" } default Once
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ScheduleSessionMode {
        NewSession => "new_session",
        /// Every fired Task submits into the session of the first one.
        ReuseSession => "reuse_session",
    } default NewSession
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Priority { Low => "low", Medium => "medium", High => "high" } default Medium
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ScheduleStatus {
        Pending => "pending",
        Active => "active",
        Paused => "paused",
        Completed => "completed",
        Cancelled => "cancelled",
    } default Pending
}
