//! M2 gate (tool loop part): scripted gateway, real SQLite, host tools.
//!
//! Skill reload and the pinned snapshot were added by ticket 15; resume after restart by 14.
#[path = "m2_tool_loop/cases.rs"]
mod cases;
#[path = "m2_tool_loop/skills_reload.rs"]
mod skills_reload;
#[path = "m2_tool_loop/support.rs"]
mod support;
