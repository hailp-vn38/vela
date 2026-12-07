//! M1 gate: one agent, scripted gateway, real SQLite. Ported from the old crate's `m1_single_agent`.
//!
//! Cancel, crash recovery and resume after restart were added by ticket 14; archive and live
//! reconfigure by ticket 15.
#[path = "m1_single_agent/access.rs"]
mod access;
#[path = "m1_single_agent/lifecycle.rs"]
mod lifecycle;
#[path = "m1_single_agent/live_config.rs"]
mod live_config;
#[path = "m1_single_agent/retry.rs"]
mod retry;
#[path = "m1_single_agent/support.rs"]
mod support;
