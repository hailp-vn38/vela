//! M4 gate: continuous execution (steps cap, compaction, streaming, long child) with a scripted
//! gateway and real SQLite. Ported from the old crate's `m4_continuous`.
//!
//! The two budget tests were added by ticket 15.
#[path = "m4_continuous/budget.rs"]
mod budget;
#[path = "m4_continuous/step_caps_and_compaction.rs"]
mod step_caps_and_compaction;
#[path = "m4_continuous/streaming_and_timeouts.rs"]
mod streaming_and_timeouts;
#[path = "m4_continuous/followup_waiting.rs"]
mod followup_waiting;
#[path = "m4_continuous/support.rs"]
mod support;
