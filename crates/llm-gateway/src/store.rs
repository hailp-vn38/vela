//! SQL the gateway runs against the shared database: its own account and model rows, and the
//! `llm` providers that name a gateway binding.
pub(crate) mod accounts;
pub(crate) mod models;
pub(crate) mod providers;
