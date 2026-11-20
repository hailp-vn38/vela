//! Shared HTTP MCP adapter for any server-owned tool host.

use crate::tools::host::{HostCallContext, ServerToolHost};
use rmcp::{ErrorData, RoleServer, ServerHandler, model::*, service::RequestContext};
use serde_json::Value;
use std::sync::Arc;

pub(super) struct McpEndpoint<H: ServerToolHost> {
    host: Arc<H>,
}

impl<H: ServerToolHost> Clone for McpEndpoint<H> {
    fn clone(&self) -> Self {
        Self {
            host: Arc::clone(&self.host),
        }
    }
}

impl<H: ServerToolHost> McpEndpoint<H> {
    pub(super) fn new(host: Arc<H>) -> Self {
        Self { host }
    }
}

/// The endpoint's auth middleware inserts the host's own context type, so a request authenticated
/// for one host can never be read as another host's caller.
fn context<C: HostCallContext>(ctx: &RequestContext<RoleServer>) -> Result<C, ErrorData> {
    ctx.extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<C>())
        .cloned()
        .ok_or_else(|| ErrorData::invalid_request("unauthorized", None))
}

impl<H: ServerToolHost> ServerHandler for McpEndpoint<H> {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::default();
        info.capabilities = ServerCapabilities::builder().enable_tools().build();
        info
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|params| params.cursor.is_some()) {
            return Err(ErrorData::invalid_params("invalid_cursor", None));
        }
        let context = context::<H::Context>(&ctx)?;
        Ok(ListToolsResult {
            tools: self
                .host
                .list_tools(&context)
                .into_iter()
                .map(|definition| {
                    Tool::new(
                        definition.name,
                        definition.description,
                        definition
                            .parameters
                            .as_object()
                            .cloned()
                            .unwrap_or_default(),
                    )
                })
                .collect(),
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let mut context = context::<H::Context>(&ctx)?;
        context.set_cancellation(ctx.ct.clone());
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let result = match self
            .host
            .call_tool(&context, &request.name, arguments)
            .await
        {
            Ok(value) => CallToolResult::structured(value),
            Err(failure) => {
                CallToolResult::error(vec![ContentBlock::text(failure.message().to_owned())])
            }
        };
        Ok(result.into())
    }
}
