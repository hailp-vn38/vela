//! Agent and task orchestration runtime.
#[macro_use]
mod text_enum;
mod model;
pub use model::{
    GatewayError, ModelGateway, ModelMessage, ModelParams, ModelProvider, ModelRequest,
    ModelResponse, ModelRole, ModelTool, ModelToolCall, ModelUsage, ReasoningEffort, StreamEvent,
    StreamSink, strip_thinking_blocks,
};
mod error;
mod skill;
mod tool;
pub use error::{ConfigReason, ErrorCode, OrchestratorError};
pub use skill::{
    SkillCatalogScan, SkillDocument, SkillDocumentError, SkillReloadReport, SkillSummary,
    scan_skill_catalog, valid_skill_id,
};
mod agent;
pub(crate) use agent::AgentRegistry;
pub use agent::{AgentDefinition, AgentMode};
mod config;
pub use config::{RequestLimits, RuntimeConfig};
mod types;
pub use tool::{
    CODE_TOOL_RETRY_LATER, CancelReason, CancelSignal, OperationUpdate, ToolDescriptor, ToolEffect,
    ToolError, ToolOperation, ToolOperationStatus, ToolOperationSummary, ToolOutcome, ToolScope,
};
pub use tool::{HostTool, ToolContext};
pub use types::{
    AcceptedTurn, AgentResult, ArtifactRef, ArtifactRole, CODE_BUDGET_EXHAUSTED,
    CODE_STEP_LIMIT_REACHED, CallerContext, FamilyArtifact, FamilySnapshot, HistoryHit,
    HistorySearch, InvocationSnapshot, InvocationStatus, MessageRole, MessageToolCall, MessageView,
    OperatorContext, Page, PageRequest, ResultError, RunBudget, RunSnapshot, RunStatus, RunSummary,
    SessionFilter, SessionPolicy, SessionSearch, SessionSnapshot, SessionSummary, SubmitOptions,
    TurnSummary, VerifiedToolResolution, WaitingDescendant,
};

mod artifact;
pub use artifact::{ArtifactDownload, ArtifactInput};
pub use tool::{ArtifactReader, ToolArtifacts, ToolCheckpoint, ToolOperationHandle};

mod clock;
pub use clock::{Clock, SystemClock};
pub mod task;
pub use task::tools::{TaskToolError, TaskToolSpec};
pub use task::{
    AgentCatalogEntry, CreateTask, DEFAULT_OWNER_ID, DEFAULT_WORKSPACE_ID, Followup,
    FollowupStatus, ResolveStuckTool, ScopeFilter, StuckToolDecision, Task, TaskDetail, TaskEvent,
    TaskFilter, TaskRecipeRequest, TaskScope, TaskSource, TaskStatus,
};
mod recipe;
pub use recipe::{
    RecipeDecision, RecipeMetadata, RecipeProgress, RecipeStepKind, RecipeStepOutline,
    RecipeValidationError, TaskRecipe, TaskRecipeView, is_recipe_root_agent,
    validate_recipe_params, validate_recipe_schema,
};
mod schedule;
pub use schedule::{
    CreateSchedule, Priority, ScheduleActionKind, ScheduleFilter, ScheduleKind,
    ScheduleSessionMode, ScheduleStatus, ScheduleView,
};
mod feed;
pub use feed::{ExecutionEvent, FeedItem, Subscription, TaskSubscription};
mod store;

#[cfg(feature = "test-support")]
pub mod test_support;

mod run;
pub use run::{
    Agents, Artifacts, MAX_SUBMIT_ARTIFACTS, Operations, Orchestrator, OrchestratorBuilder,
    OrchestratorConfig, Schedules, Sessions, Skills, TaskTools, Tasks,
};
