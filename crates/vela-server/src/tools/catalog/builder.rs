use super::{CatalogCandidate, SessionToolCatalog, ToolRoute};
use crate::{
    providers::llm::ToolDefinition,
    tools::{device_mcp::LlmVisibleTool, system_mcp::SessionSystemMcp},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CatalogSource {
    Builtin,
    Device,
    External,
    System,
}

impl CatalogSource {
    fn name(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Device => "device",
            Self::External => "external",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct CatalogBuilder {
    candidates: Vec<CatalogCandidate>,
    offers_other_answer_changing_tools: bool,
    has_task_suite_tools: bool,
}

impl CatalogBuilder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn set_offers_answer_changing_tools(&mut self, offers: bool) {
        self.offers_other_answer_changing_tools = offers;
    }

    pub(crate) fn set_has_task_suite_tools(&mut self, has_tools: bool) {
        self.has_task_suite_tools = has_tools;
    }

    pub(crate) fn add_builtin(
        &mut self,
        name: impl Into<String>,
        definition: Option<ToolDefinition>,
        route: ToolRoute,
    ) {
        self.add(CatalogSource::Builtin, name, definition, route, true);
    }

    pub(crate) fn add(
        &mut self,
        source: CatalogSource,
        name: impl Into<String>,
        definition: Option<ToolDefinition>,
        route: ToolRoute,
        builtin: bool,
    ) {
        self.candidates.push(CatalogCandidate {
            name: name.into(),
            definition,
            route,
            source,
            builtin,
        });
    }

    pub(crate) fn add_device_tools(&mut self, tools: Vec<LlmVisibleTool>) {
        let mut candidates = Vec::with_capacity(tools.len());
        for tool in tools {
            candidates.push(CatalogCandidate {
                name: tool.llm_name.clone(),
                definition: Some(ToolDefinition {
                    name: tool.llm_name.clone(),
                    description: tool.description.clone(),
                    parameters: tool.input_schema.clone(),
                }),
                route: ToolRoute::DeviceMcp(tool),
                source: CatalogSource::Device,
                builtin: false,
            });
        }
        let index = self
            .candidates
            .iter()
            .position(|candidate| {
                matches!(
                    candidate.source,
                    CatalogSource::External | CatalogSource::System
                )
            })
            .unwrap_or(self.candidates.len());
        drop(self.candidates.splice(index..index, candidates));
    }

    pub(crate) fn add_system_tools(&mut self, system: SessionSystemMcp) {
        for definition in &system.tools {
            self.add(
                CatalogSource::System,
                definition.name.clone(),
                Some(definition.clone()),
                ToolRoute::SystemMcp(system.clone()),
                false,
            );
        }
    }

    pub(crate) fn remove_source(&mut self, source: CatalogSource) {
        self.candidates
            .retain(|candidate| candidate.source != source);
    }

    pub(super) fn build_catalog(self) -> SessionToolCatalog {
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, candidate) in self.candidates.iter().enumerate() {
            by_name.entry(&candidate.name).or_default().push(index);
        }

        let mut accepted = HashSet::new();
        let mut builtin_names = HashSet::new();
        for (name, indices) in &by_name {
            let builtin_indices: Vec<_> = indices
                .iter()
                .copied()
                .filter(|index| self.candidates[*index].builtin)
                .collect();
            if let Some(first) = builtin_indices.first() {
                builtin_names.insert((*name).to_owned());
                accepted.insert(*first);
                continue;
            }

            let mut sources = Vec::new();
            for index in indices {
                let source = self.candidates[*index].source;
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
            if sources.len() > 1 {
                for pair in sources.windows(2) {
                    tracing::warn!(
                        event = "session_tool_name_collision",
                        name = *name,
                        first_source = pair[0].name(),
                        second_source = pair[1].name(),
                        "Tool name collision removed from the session catalog"
                    );
                }
                continue;
            }
            accepted.extend(indices.iter().copied());
        }
        drop(by_name);

        // Builtin names always win, including a builtin route that is currently Disabled.
        let mut definitions = Vec::new();
        let mut routes = HashMap::new();
        for (index, candidate) in self.candidates.iter().enumerate() {
            if !accepted.contains(&index) {
                continue;
            }
            if candidate.builtin && builtin_names.contains(&candidate.name) {
                routes
                    .entry(candidate.name.clone())
                    .or_insert_with(|| candidate.route.clone());
                if let Some(definition) = &candidate.definition {
                    definitions.push(definition.clone());
                }
            } else if !builtin_names.contains(&candidate.name) {
                routes
                    .entry(candidate.name.clone())
                    .or_insert_with(|| candidate.route.clone());
                if let Some(definition) = &candidate.definition {
                    definitions.push(definition.clone());
                }
            }
        }

        SessionToolCatalog {
            definitions,
            routes,
            offers_other_answer_changing_tools: self.offers_other_answer_changing_tools,
            has_task_suite_tools: self.has_task_suite_tools,
            builder: self,
        }
    }
}
