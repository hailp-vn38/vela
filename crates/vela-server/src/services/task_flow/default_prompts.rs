//! Default agent system prompts, kept as Markdown files in `crates/vela-server/prompts/<id>.md`.
//!
//! Changing a default prompt means adding the SHA-256 of the previous text to
//! `agent_settings::persistence::OLD_DEFAULT_PROMPTS` in the same commit, so an Admin override
//! that is a verbatim copy of the old default is recognised and dropped.

pub(crate) const DAILY_ROOT: &str = include_str!("../../../prompts/daily_root.md");
pub(crate) const WIKI_ROOT: &str = include_str!("../../../prompts/wiki_root.md");
pub(crate) const WIKI_INGESTOR: &str = include_str!("../../../prompts/wiki_ingestor.md");
pub(crate) const WIKI_REVIEWER: &str = include_str!("../../../prompts/wiki_reviewer.md");
pub(crate) const WIKI_CURATOR: &str = include_str!("../../../prompts/wiki_curator.md");
pub(crate) const WIKI_RESEARCHER: &str = include_str!("../../../prompts/wiki_researcher.md");
pub(crate) const SOURCE_COLLECTOR: &str = include_str!("../../../prompts/source_collector.md");
pub(crate) const REPORT_STAGER: &str = include_str!("../../../prompts/report_stager.md");
pub(crate) const MEDIA_CREATOR: &str = include_str!("../../../prompts/media_creator.md");
pub(crate) const MEDIA_PROCESSOR: &str = include_str!("../../../prompts/media_processor.md");
pub(crate) const REMINDER_PLANNER: &str = include_str!("../../../prompts/reminder_planner.md");

/// Default prompt of the built-in agent `agent_id`, or `None` for an unknown id. `AGENT_SPECS`
/// is the one list pairing agent ids with these prompts.
#[cfg(test)]
pub(crate) fn default_prompt(agent_id: &str) -> Option<&'static str> {
    super::find_agent_spec(agent_id).map(|spec| spec.default_prompt)
}
