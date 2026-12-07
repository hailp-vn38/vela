/// Kiểm tra một chuỗi JSON có chứa đúng string literal `target_id` ở bất kỳ trường nào hay không.
pub(super) fn json_mentions_id(raw_json: &str, target_id: &str) -> bool {
    if target_id.is_empty() {
        return false;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return false;
    };
    value_mentions_id(&value, target_id)
}

fn value_mentions_id(v: &serde_json::Value, target_id: &str) -> bool {
    match v {
        serde_json::Value::String(s) => s == target_id,
        serde_json::Value::Array(items) => items.iter().any(|x| value_mentions_id(x, target_id)),
        serde_json::Value::Object(map) => map.values().any(|x| value_mentions_id(x, target_id)),
        _ => false,
    }
}
