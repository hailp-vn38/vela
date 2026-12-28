use super::*;

#[test]
fn extract_message_item_text_reads_done_item_content() {
    let item = json!({
        "type": "message",
        "role": "assistant",
        "content": [
            { "type": "output_text", "text": "Mesut Özil sinh ngày 15/10/1988." }
        ]
    });
    assert_eq!(
        extract_message_item_text(&item),
        "Mesut Özil sinh ngày 15/10/1988."
    );
}

#[test]
fn usage_limit_body_gives_the_reset_time() {
    let body = |fields: &str| format!(r#"{{"error":{{"type":"usage_limit_reached",{fields}}}}}"#);
    assert_eq!(
        usage_reset_secs(&body(r#""resets_at":1500"#), 1000),
        Some(500)
    );
    assert_eq!(
        usage_reset_secs(&body(r#""resets_at":900,"resets_in_seconds":40"#), 1000),
        Some(40)
    );
    assert_eq!(usage_reset_secs(&body(r#""message":"x""#), 1000), None);
    assert_eq!(
        usage_reset_secs(r#"{"error":{"type":"other","resets_at":1500}}"#, 1000),
        None
    );
}
