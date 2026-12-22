use serde_json::Value;

pub(crate) fn browse_id(root: &Value) -> Option<String> {
    let mut tabs = Vec::new();
    super::common::collect_renderers(root, "tabRenderer", &mut tabs);
    tabs.into_iter().find_map(|tab| {
        (tab.get("title").and_then(Value::as_str) == Some("Lời nhạc"))
            .then(|| tab.pointer("/endpoint/browseEndpoint/browseId"))
            .flatten()
            .and_then(Value::as_str)
            .filter(|id| id.starts_with("MPLY"))
            .map(str::to_owned)
    })
}

pub(crate) fn text(root: &Value) -> Option<String> {
    let mut shelves = Vec::new();
    super::common::collect_renderers(root, "musicDescriptionShelfRenderer", &mut shelves);
    shelves
        .first()?
        .get("description")
        .and_then(super::common::text)
}
