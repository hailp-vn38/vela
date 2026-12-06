//! Task commands and reads on a running orchestrator. A Task lives in the same database as its
//! session, so creating one and submitting its first turn is a single transaction.
use super::Orchestrator;

mod control;
mod core;
mod create;
mod read;
mod recipe;
mod recovery;
mod settle;
mod watcher;

pub(crate) use core::TaskCore;
pub(super) use create::TaskCtx;

pub struct Tasks<'a>(pub(super) &'a Orchestrator);
