//! Enumerations stored as text columns of `schedules`.
use serde::{Deserialize, Serialize};

macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal),+ $(,)? } default $default:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$vmeta])* $variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub(crate) fn from_db(text: &str) -> Self {
                match text {
                    $($text => Self::$variant,)+
                    _ => Self::$default,
                }
            }
        }
    };
}

text_enum! {
    ScheduleActionKind {
        /// Only emits a reminder event.
        NotifyOnly => "notify_only",
        /// Creates a Task when due.
        SpawnTask => "spawn_task",
    } default NotifyOnly
}

text_enum! {
    ScheduleKind { Once => "once", Cron => "cron" } default Once
}

text_enum! {
    ScheduleSessionMode {
        NewSession => "new_session",
        /// Every fired Task submits into the session of the first one.
        ReuseSession => "reuse_session",
    } default NewSession
}

text_enum! {
    Priority { Low => "low", Medium => "medium", High => "high" } default Medium
}

text_enum! {
    ScheduleStatus {
        Pending => "pending",
        Active => "active",
        Paused => "paused",
        Completed => "completed",
        Cancelled => "cancelled",
    } default Pending
}
