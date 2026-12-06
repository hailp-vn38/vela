use crate::limits::{Limits, serve_call};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
};
use wiki::{Access, Policy, WikiTools};

#[derive(Clone)]
pub struct StdioHandler {
    pub tools: WikiTools,
    pub policy: Policy,
    pub limits: Limits,
}

impl StdioHandler {
    fn access(&self) -> Access {
        if self.policy.allow_write {
            Access::ReadWrite
        } else {
            Access::ReadOnly
        }
    }
}

impl ServerHandler for StdioHandler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            rmcp::model::Implementation::new("wiki-mcp", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _ctx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request
            .as_ref()
            .is_some_and(|params| params.cursor.is_some())
        {
            return Err(ErrorData::invalid_params("invalid_cursor", None));
        }
        Ok(ListToolsResult {
            tools: self
                .tools
                .definitions(&self.policy)
                .into_iter()
                .map(|tool| {
                    Tool::new(
                        tool.name,
                        tool.description,
                        tool.parameters.as_object().cloned().unwrap_or_default(),
                    )
                })
                .collect(),
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args = serde_json::Value::Object(request.arguments.unwrap_or_default());
        let result = serve_call(
            &self.limits,
            &self.tools,
            self.access(),
            &request.name,
            args,
        )
        .await;
        let result = match result {
            Ok(value) => CallToolResult::structured(value.to_value()),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
        };
        Ok(result.into())
    }
}
