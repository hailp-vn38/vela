use serde_json::Value;

use crate::Page;

pub(crate) fn parse(root: &Value) -> Page {
    super::common::page(root, "Danh sách phát")
}
