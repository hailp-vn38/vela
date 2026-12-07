//! M5 gate: recovery and lifecycle with a scripted gateway and real SQLite. Ported from the old
//! crate's `m5_recovery`.
//!
//! A "dead process" is built with SQL (build, shutdown, write a half-finished state, build again) so
//! each crash window is controlled; real process crashes are in `m5_process.rs`.
//!
//! Not ported: `migration_preserves_runs` (one migration now, no legacy schema). The budget tests
//! and the random fault jobs were added by ticket 15.
#![allow(unused_imports)]
#[path = "m5_recovery/attempts_and_routing.rs"]
mod attempts_and_routing;
#[path = "m5_recovery/budget.rs"]
mod budget;
#[path = "m5_recovery/cases6.rs"]
mod cases6;
#[path = "m5_recovery/concurrency_and_retry.rs"]
mod concurrency_and_retry;
#[path = "m5_recovery/crash.rs"]
mod crash;
#[path = "m5_recovery/resumable_retry.rs"]
mod resumable_retry;
#[path = "m5_recovery/resumable_tools.rs"]
mod resumable_tools;
#[path = "m5_recovery/resume_and_resolution.rs"]
mod resume_and_resolution;
#[path = "m5_recovery/routing_and_cancel.rs"]
mod routing_and_cancel;
#[path = "m5_recovery/seed.rs"]
mod seed;
#[path = "m5_recovery/shutdown.rs"]
mod shutdown;
#[path = "m5_recovery/support.rs"]
mod support;
use attempts_and_routing::*;
use cases6::*;
use concurrency_and_retry::*;
use resumable_retry::*;
use resumable_tools::*;
use resume_and_resolution::*;
use routing_and_cancel::*;
use seed::*;
use shutdown::*;
use support::*;
