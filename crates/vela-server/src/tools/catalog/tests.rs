use super::*;
use crate::tools::{
    builtin::BuiltinTool,
    device_mcp::LlmVisibleTool,
    host::{HostRoute, ServerToolHost},
    knowledge_mcp::KnowledgeToolContext,
    outcome::{CommonFailure, ToolFailure, ToolSource},
};
use async_trait::async_trait;
use serde_json::Value;
use std::{sync::Arc, time::Duration};

struct WikiHost;

#[async_trait]
impl ServerToolHost for WikiHost {
    type Context = KnowledgeToolContext;

    fn list_tools(&self, _context: &KnowledgeToolContext) -> Vec<ToolDefinition> {
        vec![definition("server_wiki_search")]
    }

    async fn call_tool(
        &self,
        _context: &KnowledgeToolContext,
        _name: &str,
        _arguments: Value,
    ) -> Result<Value, ToolFailure> {
        Err(ToolFailure::common(CommonFailure::InvalidArguments))
    }
}

fn wiki_route() -> HostRoute {
    HostRoute::new(
        Arc::new(WikiHost),
        KnowledgeToolContext {
            access: crate::tools::knowledge_mcp::KnowledgeMcpAccess::ReadOnly,
            cancellation: tokio_util::sync::CancellationToken::new(),
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
        },
        ToolSource::Knowledge,
        4_096,
        Some(Duration::from_secs(5)),
        true,
    )
}

fn definition(name: &str) -> ToolDefinition {
    ToolDefinition {
        name: name.to_owned(),
        description: format!("{name} description"),
        parameters: serde_json::json!({"type":"object"}),
    }
}

fn device_route(name: &str) -> ToolRoute {
    ToolRoute::DeviceMcp(LlmVisibleTool {
        llm_name: name.to_owned(),
        original_name: name.to_owned(),
        description: format!("{name} description"),
        input_schema: serde_json::json!({"type":"object"}),
    })
}

#[test]
fn catalog_builder_preserves_the_admission_order() {
    let mut builder = CatalogBuilder::new();
    for (source, name) in [
        (CatalogSource::Builtin, "builtin_first"),
        (CatalogSource::Builtin, "builtin_second"),
        (CatalogSource::Device, "device_tool"),
        (CatalogSource::External, "external_tool"),
        (CatalogSource::System, "system_tool"),
    ] {
        if source == CatalogSource::Builtin {
            builder.add_builtin(
                name,
                Some(definition(name)),
                ToolRoute::Builtin(BuiltinTool::EndConversation),
            );
        } else {
            builder.add(
                source,
                name,
                Some(definition(name)),
                device_route(name),
                false,
            );
        }
    }

    let catalog = builder.build();
    let names = catalog
        .definitions()
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "builtin_first",
            "builtin_second",
            "device_tool",
            "external_tool",
            "system_tool",
        ]
    );
}

#[test]
fn device_discovery_inserts_its_tools_before_external_and_system_sources() {
    let mut builder = CatalogBuilder::new();
    builder.add_builtin(
        "exit",
        Some(definition("exit")),
        ToolRoute::Builtin(BuiltinTool::EndConversation),
    );
    builder.add(
        CatalogSource::External,
        "external_tool",
        Some(definition("external_tool")),
        device_route("external_tool"),
        false,
    );
    builder.add(
        CatalogSource::System,
        "system_tool",
        Some(definition("system_tool")),
        device_route("system_tool"),
        false,
    );

    let catalog = builder.build().with_device_tools(vec![LlmVisibleTool {
        llm_name: "device_tool".to_owned(),
        original_name: "Device/Tool".to_owned(),
        description: "device description".to_owned(),
        input_schema: serde_json::json!({"type":"object"}),
    }]);
    let names = catalog
        .definitions()
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        ["exit", "device_tool", "external_tool", "system_tool"]
    );
}

#[test]
fn catalog_builder_drops_both_non_builtin_collisions() {
    let mut builder = CatalogBuilder::new();
    builder.add(
        CatalogSource::Device,
        "shared_name",
        Some(definition("shared_name")),
        device_route("shared_name"),
        false,
    );
    builder.add(
        CatalogSource::System,
        "shared_name",
        Some(definition("shared_name")),
        device_route("shared_name"),
        false,
    );

    let catalog = builder.build();
    assert!(catalog.definitions().is_empty());
    assert!(catalog.resolve("shared_name").is_none());
}

#[test]
fn disabled_builtin_is_hidden_but_resolves_to_its_legacy_code() {
    let mut builder = CatalogBuilder::new();
    builder.add_builtin(
        "server_memory_recall",
        None,
        ToolRoute::Disabled {
            code: "memory_disabled",
        },
    );

    let catalog = builder.build();
    assert!(catalog.definitions().is_empty());
    assert!(matches!(
        catalog.resolve("server_memory_recall"),
        Some(ToolRoute::Disabled {
            code: "memory_disabled"
        })
    ));
}

#[test]
fn builtin_wins_over_a_non_builtin_collision() {
    let mut builder = CatalogBuilder::new();
    builder.add_builtin(
        "server_wiki_search",
        Some(definition("server_wiki_search")),
        ToolRoute::Host(wiki_route()),
    );
    builder.add(
        CatalogSource::Device,
        "server_wiki_search",
        Some(definition("server_wiki_search")),
        device_route("server_wiki_search"),
        false,
    );

    let catalog = builder.build();
    assert_eq!(catalog.definitions().len(), 1);
    assert!(matches!(
        catalog.resolve("server_wiki_search"),
        Some(ToolRoute::Host(HostRoute {
            source: ToolSource::Knowledge,
            requires_llm_continuation: true,
            ..
        }))
    ));
}

#[test]
fn duplicate_name_within_one_source_is_listed_and_routed_once() {
    let mut builder = CatalogBuilder::new();
    for description in ["first", "second"] {
        let mut definition = definition("system_tool");
        definition.description = description.to_owned();
        builder.add(
            CatalogSource::System,
            "system_tool",
            Some(definition),
            device_route("system_tool"),
            false,
        );
    }

    let catalog = builder.build();
    assert_eq!(catalog.definitions().len(), 1);
    assert_eq!(catalog.definitions()[0].description, "first");
    assert!(catalog.resolve("system_tool").is_some());
}
