mod add_to_sources;
mod descriptor;
mod guardrails;
pub(super) mod identity;
mod markdown;
pub(super) mod preview;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use orchestrator::HostTool;
use wiki::Wiki;

use crate::{
    config::OrchestratorSectionConfig, services::task_flow::autoflow::ledger::CollectionLedger,
};

use super::pdf::{SharedPdfState, pdf_host_tools};
use super::youtube::{YoutubeCollectorEnv, youtube_host_tools};
use add_to_sources::AddToSourcesTool;

pub(crate) type OnSourceSaved = Arc<dyn Fn(&str) + Send + Sync>;

/// Build the collection tools around one PDF conversion cache and one YouTube collector.
pub(crate) fn collection_host_tools(
    config: &OrchestratorSectionConfig,
    wiki: Wiki,
    ledger: CollectionLedger,
    on_source_saved: OnSourceSaved,
) -> Vec<Arc<dyn HostTool>> {
    let youtube = Arc::new(YoutubeCollectorEnv::new(
        wiki.clone(),
        Arc::clone(&on_source_saved),
        config.work_dir.join("yt"),
        ledger,
    ));
    let pdf = Arc::new(SharedPdfState::new(
        wiki.clone(),
        Arc::clone(&on_source_saved),
        config.work_dir.join("pdf"),
    ));
    build_tools(wiki, on_source_saved, youtube, pdf)
}

fn build_tools(
    wiki: Wiki,
    on_source_saved: OnSourceSaved,
    youtube: Arc<YoutubeCollectorEnv>,
    pdf: Arc<SharedPdfState>,
) -> Vec<Arc<dyn HostTool>> {
    let mut tools = youtube_host_tools(Arc::clone(&youtube));
    tools.extend(pdf_host_tools(Arc::clone(&pdf)));
    tools.push(
        AddToSourcesTool::new(wiki, on_source_saved)
            .with_youtube_env(youtube)
            .with_pdf_state(pdf)
            .into_host_tool(),
    );
    tools
}
