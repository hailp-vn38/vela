//! M5 gate: recovery and lifecycle with a scripted gateway and real SQLite. Ported from the old
//! crate's `m5_recovery`.
//!
//! A "dead process" is built with SQL (build, shutdown, write a half-finished state, build again) so
//! each crash window is controlled; real process crashes are in `m5_process.rs`.
//!
//! Not ported: `migration_preserves_runs` (one migration now, no legacy schema). The budget tests
//! and the random fault jobs were added by ticket 15.
#![allow(unused_imports)]
#[path = "m5_recovery/budget.rs"]
mod budget;
#[path = "m5_recovery/cases1.rs"]
mod cases1;
#[path = "m5_recovery/cases2.rs"]
mod cases2;
#[path = "m5_recovery/cases3.rs"]
mod cases3;
#[path = "m5_recovery/cases4.rs"]
mod cases4;
#[path = "m5_recovery/cases5.rs"]
mod cases5;
#[path = "m5_recovery/cases6.rs"]
mod cases6;
#[path = "m5_recovery/cases7.rs"]
mod cases7;
#[path = "m5_recovery/cases8.rs"]
mod cases8;
#[path = "m5_recovery/crash.rs"]
mod crash;
#[path = "m5_recovery/support.rs"]
mod support;
use cases1::*;
use cases2::*;
use cases3::*;
use cases4::*;
use cases5::*;
use cases6::*;
use cases7::*;
use cases8::*;
use support::*;
