use super::{ClientMessage, parse_client_message};

#[test]
fn direct_speech_requires_string_text_and_request_id() {
    assert_eq!(
        parse_client_message(
            r#"{"type":"direct_speech","session_id":"s","request_id":"rem-42","text":"Đến giờ uống thuốc"}"#
        ),
        Ok(ClientMessage::DirectSpeech {
            session_id: Some("s".into()),
            request_id: "rem-42".into(),
            text: "Đến giờ uống thuốc".into(),
        })
    );
    for malformed in [
        r#"{"type":"direct_speech","session_id":"s","request_id":"r"}"#,
        r#"{"type":"direct_speech","session_id":"s","text":"hello"}"#,
        r#"{"type":"direct_speech","session_id":"s","request_id":42,"text":"hello"}"#,
        r#"{"type":"direct_speech","session_id":"s","request_id":"r","text":42}"#,
    ] {
        assert_eq!(parse_client_message(malformed), Ok(ClientMessage::Unknown));
    }
}
