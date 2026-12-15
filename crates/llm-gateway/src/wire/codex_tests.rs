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
