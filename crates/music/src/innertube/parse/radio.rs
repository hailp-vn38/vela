use serde_json::Value;

use crate::Track;

pub(crate) fn parse(root: &Value) -> Vec<Track> {
    let mut renderers = Vec::new();
    super::common::collect_renderers(root, "playlistPanelVideoRenderer", &mut renderers);
    renderers
        .into_iter()
        .filter(|renderer| renderer.get("selected").and_then(Value::as_bool) != Some(true))
        .filter_map(super::common::track)
        .collect()
}
