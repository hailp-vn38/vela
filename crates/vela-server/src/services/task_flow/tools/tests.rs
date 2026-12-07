//! Tool names the server registers in place of the `orchestrator-flow` toolkit (tickets 22–24).

use std::sync::Arc;

use super::media::server_media_host_tools;
use super::{HtmlWorkspace, report_host_tools, web_host_tools};
use crate::services::task_flow::agent_settings::CatalogMediaBackend;

#[test]
fn server_tools_keep_the_flow_tool_names() {
    let dir = std::env::temp_dir().join("server-tool-names");
    let backend = Arc::new(CatalogMediaBackend::from_catalog(Vec::new()));
    let mut tools = server_media_host_tools(&backend, &dir);
    tools.extend(web_host_tools(Arc::new(HtmlWorkspace::default())));
    tools.extend(report_host_tools(dir));
    let mut names: Vec<String> = tools.iter().map(|t| t.descriptor().name).collect();
    names.sort();

    // Names the flow 0.6.1 toolkit registered for these tools (agents' allow-lists depend on them).
    let mut flow_names = [
        "artifact_create",
        "tts_synthesize",
        "asr_transcribe",
        "image_create",
        "video_create",
        "video_concat",
        "fetch_html",
        "html_extract_metadata",
        "html_extract_article",
        "html_extract_feed",
        "html_extract_links",
        "html_select_elements",
        "markdown_create",
        "markdown_read",
    ];
    flow_names.sort_unstable();
    assert_eq!(names, flow_names);
}
