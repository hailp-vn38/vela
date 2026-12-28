use serde_json::Value;

use crate::{Item, SearchKind};

pub(crate) fn parse(root: &Value, kind: SearchKind) -> Vec<Item> {
    let mut items = Vec::new();
    for name in [
        "musicResponsiveListItemRenderer",
        "musicTwoRowItemRenderer",
        "musicCardShelfRenderer",
    ] {
        let mut renderers = Vec::new();
        super::common::collect_renderers(root, name, &mut renderers);
        items.extend(renderers.into_iter().filter_map(super::common::item));
    }
    items.retain(|item| {
        matches!(
            (kind, item),
            (SearchKind::Songs, Item::Track(_))
                | (SearchKind::Albums, Item::Album(_))
                | (SearchKind::Playlists, Item::Playlist(_))
                | (SearchKind::Artists, Item::Artist(_))
                | (SearchKind::All, _)
        )
    });
    items
}
