//! M3 gate: parent-child delegation with a scripted gateway and real SQLite. Ported from the old
//! crate's `m3_parent_child`. Deterministic fake gateway, not live-provider evidence.
//!
//! `delete`, `get` and the budget tests were added by ticket 15.
#[path = "m3_parent_child/delegation.rs"]
mod delegation;
#[path = "m3_parent_child/child_admission.rs"]
mod child_admission;
#[path = "m3_parent_child/child_failures.rs"]
mod child_failures;
#[path = "m3_parent_child/child_stops.rs"]
mod child_stops;
#[path = "m3_parent_child/delete.rs"]
mod delete;
#[path = "m3_parent_child/budget.rs"]
mod budget;
#[path = "m3_parent_child/cancel.rs"]
mod cancel;
#[path = "m3_parent_child/support.rs"]
mod support;
