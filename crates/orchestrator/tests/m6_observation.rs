//! M6 gate: observation (`subscribe`/`snapshot`) with a scripted gateway and real SQLite. Ported
//! from the old crate's `m6_observation`. The fault hook only distorts feed publication; the
//! reference client implements the lifecycle contract (subscribe before snapshot, refresh until
//! the revision is reached, resync on lag, periodic refresh while active). Not wire evidence.
//!
//! Not ported: `st11_configured_secrets_never_reach_events_even_when_split_across_deltas`. The
//! orchestrator is no longer given secrets; delta redaction stays covered by
//! `runtime_contract::feed_filters_families_and_redacts_secrets`.
#[path = "m6_observation/cases1.rs"]
mod cases1;
#[path = "m6_observation/cases2.rs"]
mod cases2;
#[path = "m6_observation/cases3.rs"]
mod cases3;
#[path = "m6_observation/cases4.rs"]
mod cases4;
#[path = "m6_observation/cases5.rs"]
mod cases5;
#[path = "m6_observation/observer.rs"]
mod observer;
#[path = "m6_observation/support.rs"]
mod support;
