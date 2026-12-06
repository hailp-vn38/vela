//! M1 gate: one agent, scripted gateway, real SQLite. Ported from the old crate's `m1_single_agent`.
//!
//! Not ported here (see ticket 13 comments): archive and live reconfigure (ticket 15). Cancel,
//! crash recovery and resume after restart were added by ticket 14.
#[path = "m1_single_agent/access.rs"]
mod access;
#[path = "m1_single_agent/lifecycle.rs"]
mod lifecycle;
#[path = "m1_single_agent/retry.rs"]
mod retry;
#[path = "m1_single_agent/support.rs"]
mod support;
