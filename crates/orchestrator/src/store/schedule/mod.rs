//! Schedule persistence on the same database as Tasks, so firing a schedule and creating its
//! Task can share one transaction.
mod codec;
mod fire;
mod query;
mod write;

pub(crate) use fire::ScheduleFire;
