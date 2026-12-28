use super::{Line, classify};

fn overloaded(line: &str) -> Option<bool> {
    match classify(line) {
        Line::Overloaded { at_capacity, .. } => Some(at_capacity),
        _ => None,
    }
}

#[test]
fn handshake_and_heartbeats_are_held() {
    for line in ["", ": keep-alive", "event: response.created", "data:"] {
        assert_eq!(classify(line), Line::Idle, "{line}");
    }
    assert_eq!(classify(r#"data: {"type":"keepalive"}"#), Line::Idle);
    for event in [
        "response.created",
        "response.in_progress",
        "codex.rate_limits",
    ] {
        let line = format!(r#"data: {{"type":"{event}","response":{{"error":null}}}}"#);
        assert_eq!(classify(&line), Line::Handshake, "{event}");
    }
}

#[test]
fn overloads_are_told_from_request_errors() {
    assert_eq!(
        overloaded(r#"data: {"type":"error","error":{"code":"server_is_overloaded"}}"#),
        Some(false)
    );
    assert_eq!(
        overloaded(
            r#"data: {"type":"response.failed","response":{"error":{"message":"Selected model is at capacity. Please try a different model."}}}"#
        ),
        Some(true)
    );
    assert_eq!(
        overloaded(r#"data: {"type":"error","code":"rate_limit_exceeded","message":"slow down"}"#),
        Some(false)
    );
    for line in [
        r#"data: {"type":"error","error":{"type":"invalid_request_error","message":"bad"}}"#,
        r#"data: {"type":"response.output_item.added"}"#,
        "data: [DONE]",
    ] {
        assert_eq!(classify(line), Line::Release, "{line}");
    }
}
