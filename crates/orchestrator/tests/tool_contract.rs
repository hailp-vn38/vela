use orchestrator::{
    CancelReason, CancelSignal, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError,
    ToolOutcome,
};
use tokio_util::sync::CancellationToken;

struct Echo;
#[async_trait::async_trait]
impl HostTool for Echo {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "echo".into(),
            description: "Echo text".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        _context: ToolContext,
        _args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        unreachable!()
    }
}
#[test]
fn cancellation_reason_prefers_shutdown() {
    let token = CancellationToken::new();
    let shutdown = CancellationToken::new();
    let signal = CancelSignal::new(token.clone(), shutdown.clone());
    assert_eq!(signal.reason(), None);
    token.cancel();
    assert_eq!(signal.reason(), Some(CancelReason::User));
    shutdown.cancel();
    assert_eq!(signal.reason(), Some(CancelReason::Shutdown));
    assert_eq!(Echo.descriptor().name, "echo");
}
