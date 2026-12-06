//! Timeout and concurrency limits for MCP tool calls. The tool catalog leaves
//! both to the caller.
use std::{future::Future, sync::Arc, time::Duration};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use wiki::{Access, CallCtx, ToolError, ToolResult, WikiTools};

#[derive(Clone)]
pub struct Limits {
    permits: Arc<Semaphore>,
    call_timeout: Duration,
}

impl Limits {
    pub fn new(max_concurrency: usize, call_timeout: Duration) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(max_concurrency.max(1))),
            call_timeout,
        }
    }

    /// Run `call` once a permit is free. When it outlives the timeout its
    /// token is cancelled and the call fails with `ToolError::Timeout`.
    pub async fn run<F, Fut>(&self, access: Access, call: F) -> Result<ToolResult, ToolError>
    where
        F: FnOnce(CallCtx) -> Fut,
        Fut: Future<Output = Result<ToolResult, ToolError>>,
    {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| ToolError::Unavailable)?;
        let cancel = CancellationToken::new();
        let ctx = CallCtx {
            cancel: cancel.clone(),
            ..CallCtx::new(access)
        };
        match tokio::time::timeout(self.call_timeout, call(ctx)).await {
            Ok(result) => result,
            Err(_) => {
                cancel.cancel();
                Err(ToolError::Timeout)
            }
        }
    }
}

/// One MCP tool call against `tools`, under `limits`.
pub async fn serve_call(
    limits: &Limits,
    tools: &WikiTools,
    access: Access,
    name: &str,
    args: serde_json::Value,
) -> Result<ToolResult, ToolError> {
    limits
        .run(
            access,
            |ctx| async move { tools.call(&ctx, name, args).await },
        )
        .await
}
