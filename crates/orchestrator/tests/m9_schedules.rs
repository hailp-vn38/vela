//! Schedules and the scheduler loop (ticket 17). Time is a `FakeClock`; the loop ticks every
//! 10 ms of real time, so no test sleeps long.
#[path = "m9_schedules/control.rs"]
mod control;
#[path = "m9_schedules/fire.rs"]
mod fire;
#[path = "m9_schedules/restart.rs"]
mod restart;
#[path = "m9_schedules/support.rs"]
mod support;
