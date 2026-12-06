//! Task, followup, dedupe and clock (ticket 16). Ported from the old `task_lifecycle` and
//! `scope_and_watcher` integration tests, plus the new acceptance cases.
#[path = "m8_tasks/dedupe.rs"]
mod dedupe;
#[path = "m8_tasks/lifecycle.rs"]
mod lifecycle;
#[path = "m8_tasks/scope.rs"]
mod scope;
#[path = "m8_tasks/support.rs"]
mod support;
