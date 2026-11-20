mod admission;
pub mod client;
pub(crate) mod diagnostic;
pub mod manager;
pub mod registry;
pub(crate) mod rmcp_adapter;
pub mod transport;

mod authority;

#[cfg(test)]
pub(crate) use crate::database::secrets::SecretValue;
pub(crate) use crate::database::{
    external_mcp_policy::valid_desired_url,
    secrets::{SecretRef, SecretResolveError, SecretResolver},
};
#[cfg(test)]
pub(crate) use authority::AuthorityPermit;
pub(crate) use authority::ToolAuthority;

pub use admission::ExternalMcpAdmission;
pub use client::{
    ConnectFailure, ExternalMcpClient, ExternalToolOutcome, ExternalToolsPage, RawExternalTool,
};
pub use manager::{
    ExternalMcpExclusion, ExternalMcpExclusionReason, ExternalMcpManager, ExternalMcpSnapshot,
    ResolvedExternalMcp, SessionExternalMcp,
};
pub use registry::{
    ExternalToolCatalog, MAX_EXTERNAL_TOOL_SEGMENT, ResolvedExternalTool, SchemaRejection,
    ToolPublishError, normalize_external_tool_segment, validate_external_tool_schema,
};
pub use transport::{
    ExternalMcpCallLimiter, ExternalMcpError, MAX_EXTERNAL_MCP_RESPONSE_BYTES, response_byte_cap,
};
