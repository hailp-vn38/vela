mod convert;
#[cfg(test)]
pub(super) mod fixture;
mod state;
mod tools;

use orchestrator::HostTool;
pub(super) use state::SharedPdfState;
use std::sync::Arc;

pub(super) fn pdf_host_tools(state: Arc<SharedPdfState>) -> Vec<Arc<dyn HostTool>> {
    vec![
        Arc::new(tools::AnydocInspectPdfTool {
            state: Arc::clone(&state),
        }),
        Arc::new(tools::AnydocSaveToSourcesTool { state }),
    ]
}
