use crate::wire::http::summarize_error_body;

#[test]
fn summarize_error_body_keeps_google_error_reason() {
    let body = r#"{"error":{"code":429,"message":"Resource has been exhausted (e.g. check quota).","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"MODEL_CAPACITY_EXHAUSTED"}]}}"#;
    assert_eq!(
        summarize_error_body(body),
        "error: Resource has been exhausted (e.g. check quota). (reason=MODEL_CAPACITY_EXHAUSTED)"
    );
}

use crate::wire::http::drain_next_sse_line;

#[test]
fn drain_next_sse_line_reassembles_multibyte_utf8_across_chunks() {
    let full_line = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Mesut Özil — Đội tuyển Đức\"}\n";
    let bytes = full_line.as_bytes();
    // Split right inside the 2-byte UTF-8 sequence for 'Ö' (0xC3 0x96) and 3-byte 'Đ' / 'ệ'
    let mut raw_buf = Vec::new();
    for b in bytes {
        raw_buf.push(*b);
        if *b != b'\n' {
            assert!(drain_next_sse_line(&mut raw_buf).is_none());
        }
    }
    let line = drain_next_sse_line(&mut raw_buf).expect("complete SSE line");
    assert!(raw_buf.is_empty());
    assert_eq!(
        line,
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Mesut Özil — Đội tuyển Đức\"}"
    );
}
