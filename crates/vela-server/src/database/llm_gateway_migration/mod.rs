//! Moves the legacy gateway rows to `llm_gateway_models` and the LLM provider refs that name them
//! to `gateway:<model ref>`. It runs at startup and after a backup import. A second run changes
//! nothing (G4), and a row that cannot be converted is reported and left as it was.

mod files;
mod legacy;
mod legacy_config;
mod legacy_row;
mod models;
mod pins;
mod refs;
mod report;
mod retire;
mod run;
mod usage;

#[cfg(test)]
mod tests;

pub(crate) use files::rewrite_refs_in_json;
pub(crate) use legacy_config::legacy_llm_instance_error;
pub(crate) use pins::StoredPins;
pub(crate) use report::{MigrationError, MigrationReport, MigrationSources, SkippedRow};
#[cfg(test)]
pub(crate) use retire::drop_orphaned_aliases;
pub(crate) use run::migrate;
