//! M3 gate: parent-child delegation with a scripted gateway and real SQLite. Ported from the old
//! crate's `m3_parent_child`. Deterministic fake gateway, not live-provider evidence.
//!
//! `delete`, `get` and the budget tests were added by ticket 15.
#[path = "m3_parent_child/cases1.rs"]
mod cases1;
#[path = "m3_parent_child/cases2.rs"]
mod cases2;
#[path = "m3_parent_child/cases3.rs"]
mod cases3;
#[path = "m3_parent_child/cases4.rs"]
mod cases4;
#[path = "m3_parent_child/delete.rs"]
mod delete;
#[path = "m3_parent_child/budget.rs"]
mod budget;
#[path = "m3_parent_child/cancel.rs"]
mod cancel;
#[path = "m3_parent_child/support.rs"]
mod support;
