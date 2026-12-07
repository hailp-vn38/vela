//! Which agents write the wiki and which Tasks are wiki Tasks (spec D6). One place for the
//! writer list, shared by the wiki tools, the notification bridge and the sync guard.

use orchestrator::Task;

/// Agents allowed to call the wiki's write tools.
pub(crate) const WIKI_WRITER_AGENTS: &[&str] = &["wiki_root", "wiki_ingestor", "wiki_curator"];

/// A Task whose root agent is one of the wiki writers.
pub(crate) fn is_wiki_task(task: &Task) -> bool {
    WIKI_WRITER_AGENTS.contains(&task.agent_id.as_str())
}
