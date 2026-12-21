//! Facade for LLM calls on a gateway binding. A provider builds one `Gateway` and calls
//! `open_chat` or `vision` on it; account selection, failover and the wire stay behind it.

mod call;
mod chat;
mod facade;
mod options;
mod vision;

use facade::{refused_before_lease, refused_model};

pub use facade::{Gateway, GatewayCallStream};
pub use options::CallMode;
pub(crate) use options::CallOptions;
