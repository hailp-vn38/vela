//! Recipe Tasks (ticket 18). Ported from the old `task_recipes` integration tests: a recipe is
//! declared on the builder and its root agent is made by the orchestrator.
#[path = "m9_recipes/cases_build.rs"]
mod cases_build;
#[path = "m9_recipes/cases_restart.rs"]
mod cases_restart;
#[path = "m9_recipes/cases_run.rs"]
mod cases_run;
#[path = "m9_recipes/cases_steps.rs"]
mod cases_steps;
#[path = "m9_recipes/recipes_agent.rs"]
mod recipes_agent;
#[path = "m9_recipes/recipes_tool.rs"]
mod recipes_tool;
#[path = "m9_recipes/support.rs"]
mod support;
#[path = "m9_recipes/tools.rs"]
mod tools;
