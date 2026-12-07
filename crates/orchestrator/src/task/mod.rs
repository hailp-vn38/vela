//! Public value types of Tasks. The behaviour lives in `run::tasks` (handle) and `store::task`.
mod event;
mod model;
mod request;
mod scope;
mod status;
pub mod tools;

pub use event::TaskEvent;
pub use model::{AgentCatalogEntry, Followup, Task, TaskDetail};
pub use request::{
    CreateTask, ResolveStuckTool, StuckToolDecision, TaskFilter, TaskRecipeRequest,
};
pub use scope::{DEFAULT_OWNER_ID, DEFAULT_WORKSPACE_ID, ScopeFilter, TaskScope};
pub use status::{FollowupStatus, TaskSource, TaskStatus};
