//! Agent and task orchestration runtime.
mod model;
pub use model::*;
mod error;
mod skill;
mod tool;
pub use error::{ConfigReason, ErrorCode, OrchestratorError};
pub use skill::{
    SkillCatalogScan, SkillDocument, SkillDocumentError, SkillReloadReport, SkillSummary,
    scan_skill_catalog, valid_skill_id,
};
mod agent;
pub use agent::{AgentDefinition, AgentMode, AgentRegistry};
mod config;
pub use config::{RequestLimits, RuntimeConfig};
mod types;
pub use tool::{
    CODE_TOOL_RETRY_LATER, CancelReason, CancelSignal, OperationUpdate, ToolDescriptor, ToolEffect,
    ToolError, ToolOperation, ToolOperationStatus, ToolOperationSummary, ToolOutcome, ToolScope,
};
pub use tool::{HostTool, ToolContext};
pub use types::{OperatorContext, VerifiedToolResolution, WaitingDescendant, AgentResult, CallerContext, MessageRole, MessageView, Page, PageRequest, RunStatus, SessionPolicy};

mod artifact;
pub use artifact::ArtifactInput;
pub use tool::{ArtifactReader, ToolArtifacts, ToolCheckpoint, ToolOperationHandle};
pub use types::{ArtifactRef, ArtifactRole};

mod feed;
pub use feed::{ExecutionEvent, FeedItem, Subscription};
mod store;

#[cfg(feature = "test-support")]
pub mod test_support;

mod run;
pub use run::{Orchestrator, OrchestratorBuilder, OrchestratorConfig};
