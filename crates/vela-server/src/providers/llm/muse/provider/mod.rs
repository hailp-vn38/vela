//! The Muse provider: the `LlmProvider` over the Muse VM pool, with its agent-task and durable
//! media operations.

mod muse_ops;
mod muse_provider;
mod muse_task;
#[cfg(test)]
#[path = "provider_tests.rs"]
mod provider_tests;
#[cfg(test)]
mod test_support;

pub use muse_provider::MuseProvider;
