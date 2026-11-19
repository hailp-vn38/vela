//! Session admission snapshot assembled into the shared Session Tool Catalog.

use super::*;
use crate::{
    providers::llm::ToolDefinition,
    tools::{
        builtin::{
            BuiltinTool, LEGACY_REMINDER_TOOL_NAMES, MEMORY_TOOL_NAMES, REMINDER_TOOL_NAMES,
            TASK_SUITE_TOOL_NAMES, WIKI_TOOL_NAMES, exit_tool_definition,
            is_legacy_reminder_tool_name, memory_tool_definitions, reminder_tool_definitions,
            switch_template_tool_definition,
        },
        catalog::{CatalogBuilder, CatalogSource, ToolRoute},
        host::HostRoute,
        knowledge_mcp::voice_view::KnowledgeVoiceView,
    },
};
use std::sync::Arc;

impl SessionActor {
    /// Rebuilds the immutable admission snapshot while the actor is still being assembled.
    /// Production calls this from admission setters; Device discovery later adds its one source
    /// through `SessionToolCatalog::with_device_tools`.
    pub(in crate::session::actor) fn rebuild_tool_catalog(&mut self) {
        let mut builder = CatalogBuilder::new();
        let exit = exit_tool_definition();
        builder.add_builtin(
            exit.name.clone(),
            Some(exit),
            ToolRoute::Builtin(BuiltinTool::EndConversation),
        );

        if let Some(handle) = &self.job_submit {
            for definition in handle
                .tool_definitions()
                .into_iter()
                .filter(|tool| !is_legacy_reminder_tool_name(&tool.name))
            {
                builder.add_builtin(
                    definition.name.clone(),
                    Some(definition),
                    ToolRoute::Builtin(BuiltinTool::TaskSuite),
                );
            }
        } else {
            let task_suite_names = TASK_SUITE_TOOL_NAMES
                .iter()
                .copied()
                .filter(|name| !is_legacy_reminder_tool_name(name))
                .collect::<Vec<_>>();
            add_disabled_builtins(&mut builder, &task_suite_names, "unknown_tool");
        }

        if self.reminder_tools.is_some() {
            for definition in reminder_tool_definitions() {
                builder.add_builtin(
                    definition.name.clone(),
                    Some(definition),
                    ToolRoute::Builtin(BuiltinTool::Reminder),
                );
            }
            for name in LEGACY_REMINDER_TOOL_NAMES {
                builder.add_builtin(*name, None, ToolRoute::Builtin(BuiltinTool::Reminder));
            }
        } else {
            let names = REMINDER_TOOL_NAMES
                .iter()
                .chain(LEGACY_REMINDER_TOOL_NAMES.iter())
                .copied()
                .collect::<Vec<_>>();
            add_disabled_builtins(&mut builder, &names, "reminders_disabled");
        }

        match self.session_memory.as_ref().map(|memory| memory.mode) {
            Some(mode) if mode != crate::services::memory::MemoryMode::Off => {
                let definitions = memory_tool_definitions(mode);
                let defined = definitions
                    .iter()
                    .map(|definition| definition.name.clone())
                    .collect::<std::collections::HashSet<_>>();
                for definition in definitions {
                    builder.add_builtin(
                        definition.name.clone(),
                        Some(definition),
                        ToolRoute::Builtin(BuiltinTool::Memory),
                    );
                }
                for name in MEMORY_TOOL_NAMES {
                    if !defined.contains(*name) {
                        builder.add_builtin(*name, None, ToolRoute::Builtin(BuiltinTool::Memory));
                    }
                }
            }
            _ => add_disabled_builtins(&mut builder, MEMORY_TOOL_NAMES, "memory_disabled"),
        }

        if self.session_wiki.is_some() {
            let host = Arc::new(KnowledgeVoiceView::new(Arc::clone(
                self.session_wiki.as_ref().expect("checked above"),
            )));
            let route = HostRoute::knowledge_voice(host, self.max_tool_result_chars);
            for definition in route.definitions() {
                builder.add_builtin(
                    definition.name.clone(),
                    Some(definition),
                    ToolRoute::Host(route.clone()),
                );
            }
        } else {
            add_disabled_builtins(&mut builder, WIKI_TOOL_NAMES, "wiki_disabled");
        }

        let switch = (!self.switch_catalog.is_empty())
            .then(|| switch_template_tool_definition(&self.switch_catalog.template_keys()));
        builder.add_builtin(
            crate::tools::builtin::SWITCH_TEMPLATE_TOOL_NAME,
            switch,
            ToolRoute::Builtin(BuiltinTool::SwitchTemplate),
        );

        builder.add_device_tools(self.mcp.visible.clone());

        for (server_index, server) in self.external_mcp.servers().iter().enumerate() {
            for (tool_index, tool) in server.tools().iter().enumerate() {
                builder.add(
                    CatalogSource::External,
                    tool.llm_name.clone(),
                    Some(ToolDefinition {
                        name: tool.llm_name.clone(),
                        description: tool.description.clone(),
                        parameters: tool.input_schema.clone(),
                    }),
                    ToolRoute::External {
                        server: server_index,
                        tool: tool_index,
                    },
                    false,
                );
            }
        }
        if let Some(system) = &self.system_mcp {
            builder.add_system_tools(system.clone());
        }

        builder.set_has_task_suite_tools(self.job_submit.is_some());
        builder.set_offers_answer_changing_tools(
            self.reminder_tools.is_some()
                || self.session_memory.is_some()
                || self.session_wiki.is_some()
                || !self.mcp.visible.is_empty()
                || !self.external_mcp.is_empty()
                || self
                    .system_mcp
                    .as_ref()
                    .is_some_and(|system| !system.definitions().is_empty()),
        );
        self.tool_catalog = builder.build();
    }
}

fn add_disabled_builtins(builder: &mut CatalogBuilder, names: &[&str], code: &'static str) {
    for name in names {
        builder.add_builtin(*name, None, ToolRoute::Disabled { code });
    }
}
