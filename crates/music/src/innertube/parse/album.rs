use serde_json::Value;

use crate::Page;

pub(crate) fn parse(_root: &Value) -> Page {
    super::common::page(_root, "Album")
}
