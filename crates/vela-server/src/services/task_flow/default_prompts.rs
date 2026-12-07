//! Default agent system prompts, kept as Markdown files in `crates/vela-server/prompts/<id>.md`.
//!
//! Changing a default prompt means adding the SHA-256 of the previous text to
//! `agent_settings::persistence::OLD_DEFAULT_PROMPTS` in the same commit, so an Admin override
//! that is a verbatim copy of the old default is recognised and dropped.

pub(crate) const DAILY_ROOT: &str = include_str!("../../../prompts/daily_root.md");
pub(crate) const CLOUD_WORKER: &str = include_str!("../../../prompts/cloud_worker.md");
pub(crate) const WIKI_ROOT: &str = include_str!("../../../prompts/wiki_root.md");
pub(crate) const WIKI_INGESTOR: &str = include_str!("../../../prompts/wiki_ingestor.md");
pub(crate) const WIKI_CURATOR: &str = include_str!("../../../prompts/wiki_curator.md");
pub(crate) const WIKI_RESEARCHER: &str = include_str!("../../../prompts/wiki_researcher.md");
pub(crate) const SOURCE_COLLECTOR: &str = include_str!("../../../prompts/source_collector.md");
pub(crate) const REPORT_STAGER: &str = include_str!("../../../prompts/report_stager.md");
pub(crate) const MEDIA_CREATOR: &str = include_str!("../../../prompts/media_creator.md");
pub(crate) const MEDIA_PROCESSOR: &str = include_str!("../../../prompts/media_processor.md");
pub(crate) const REMINDER_PLANNER: &str = include_str!("../../../prompts/reminder_planner.md");

/// Default prompt of the built-in agent `agent_id`, or `None` for an unknown id.
pub(crate) fn default_prompt(agent_id: &str) -> Option<&'static str> {
    Some(match agent_id {
        "daily_root" => DAILY_ROOT,
        "cloud_worker" => CLOUD_WORKER,
        "wiki_root" => WIKI_ROOT,
        "wiki_ingestor" => WIKI_INGESTOR,
        "wiki_curator" => WIKI_CURATOR,
        "wiki_researcher" => WIKI_RESEARCHER,
        "source_collector" => SOURCE_COLLECTOR,
        "report_stager" => REPORT_STAGER,
        "media_creator" => MEDIA_CREATOR,
        "media_processor" => MEDIA_PROCESSOR,
        "reminder_planner" => REMINDER_PLANNER,
        _ => return None,
    })
}

/// Agent ids that have a default prompt, in the order the prompts directory is seeded.
pub(crate) const DEFAULT_PROMPT_AGENT_IDS: [&str; 11] = [
    "daily_root",
    "cloud_worker",
    "wiki_researcher",
    "report_stager",
    "media_creator",
    "media_processor",
    "reminder_planner",
    "wiki_root",
    "source_collector",
    "wiki_ingestor",
    "wiki_curator",
];
