//! The config-file shapes that the gateway migration retired: an `llm` instance with the
//! `llm_gateway` adapter, and an `openai` instance with a `gateway_binding`. Startup refuses such a
//! file, so its model moves to `llm_gateway_models` first.

use toml::Table;

const LEGACY_ADAPTER: &str = "llm_gateway";
const LEGACY_BINDING_FIELD: &str = "gateway_binding";

/// Names the first `llm` instance that has a retired shape, or returns `None` when there is none.
/// Text that does not parse is left to the normal parser to report.
pub(crate) fn legacy_llm_instance_error(text: &str) -> Option<String> {
    let root: Table = toml::from_str(text).ok()?;
    let instances = root
        .get("providers")?
        .get("llm")?
        .get("instances")?
        .as_table()?;
    for (key, instance) in instances {
        let Some(table) = instance.as_table() else {
            continue;
        };
        let retired_adapter =
            table.get("adapter").and_then(|value| value.as_str()) == Some(LEGACY_ADAPTER);
        if retired_adapter || table.contains_key(LEGACY_BINDING_FIELD) {
            return Some(format!(
                "providers.llm.instances.{key} uses the removed llm_gateway adapter or gateway_binding: \
                 move its model into llm_gateway_models and remove this instance"
            ));
        }
    }
    None
}
