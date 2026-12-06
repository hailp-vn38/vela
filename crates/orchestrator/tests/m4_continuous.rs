//! M4 gate: continuous execution (steps cap, compaction, streaming, long child) with a scripted
//! gateway and real SQLite. Ported from the old crate's `m4_continuous`.
//!
//! The two budget tests were added by ticket 15.
#[path = "m4_continuous/budget.rs"]
mod budget;
#[path = "m4_continuous/cases1.rs"]
mod cases1;
#[path = "m4_continuous/cases2.rs"]
mod cases2;
#[path = "m4_continuous/cases3.rs"]
mod cases3;
#[path = "m4_continuous/support.rs"]
mod support;
