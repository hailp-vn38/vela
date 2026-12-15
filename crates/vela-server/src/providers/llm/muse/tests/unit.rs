use super::super::noise::{LOW_ORDER_POINTS, NoiseXXInitiator, NoiseXXResponder, x25519_dh};
use super::super::proto::{
    NoiseFrameDecoder, SERVICE_DAEMON, decode_service_request_frame, encode_application_request,
    encode_service_frame, encode_service_request, split_into_transport_frames,
};
use super::super::workflow::{
    decode_uncompressed_or_simple_png, flatten_messages, format_image_prompt, format_video_prompt,
    remove_background_to_rgba_png,
};
use super::harness::make_test_rgba_png;
use crate::providers::llm::{ChatMessage, LlmRequest};

// ============================================================================
// 1. Noise_XX_25519_AESGCM_SHA256 Handshake & Transport Cryptography Tests
// ============================================================================

#[test]
fn noise_xx_handshake_and_transport_roundtrip() {
    let mut initiator = NoiseXXInitiator::new(None).expect("initiator");
    let mut responder = NoiseXXResponder::new(None).expect("responder");

    let msg1 = initiator.write_message_1().expect("write message 1");
    assert_eq!(msg1.len(), 66);

    let _client_nonce = responder
        .read_message_1(&msg1)
        .expect("responder reads message 1");
    let msg2 = responder
        .write_message_2(b"server-cert-payload")
        .expect("responder writes message 2");
    let cert_payload = initiator
        .read_message_2(&msg2)
        .expect("initiator reads message 2");
    assert_eq!(cert_payload, b"server-cert-payload");
    let (msg3, mut client_send, mut client_recv) = initiator
        .write_message_3()
        .expect("initiator writes message 3");
    let (_msg3_payload, mut server_send, mut server_recv) = responder
        .read_message_3(&msg3)
        .expect("responder reads message 3");

    for i in 0..5 {
        let client_plain = format!("hello from client frame #{i}").into_bytes();
        let ct = client_send
            .encrypt_with_ad(&[], &client_plain)
            .expect("client encrypt");
        let dec = server_recv
            .decrypt_with_ad(&[], &ct)
            .expect("server decrypt");
        assert_eq!(dec, client_plain);

        let server_plain = format!("reply from server frame #{i}").into_bytes();
        let s_ct = server_send
            .encrypt_with_ad(&[], &server_plain)
            .expect("server encrypt");
        let s_dec = client_recv
            .decrypt_with_ad(&[], &s_ct)
            .expect("client decrypt");
        assert_eq!(s_dec, server_plain);
    }
}

#[test]
fn noise_xx_rejects_low_order_public_keys() {
    let scalar = [7u8; 32];
    for point in &LOW_ORDER_POINTS {
        let res = x25519_dh(&scalar, point);
        assert!(res.is_err(), "must reject low-order X25519 point");
    }
}

// ============================================================================
// 2. Protobuf Wire Framing & 32 KB Multi-Chunk Reassembly Tests
// ============================================================================

#[test]
fn protobuf_request_and_multi_chunk_reassembly_roundtrip() {
    let large_body: Vec<u8> = (0..100_000).map(|i| (i % 251) as u8).collect();
    let headers: &[(&str, &str)] = &[
        ("accept", "application/json"),
        ("content-type", "application/json"),
    ];
    let app_req = encode_application_request("POST", "/fs/write", headers, Some(&large_body), true);
    let svc_frame = encode_service_frame(42, &app_req);
    let svc_req = encode_service_request(SERVICE_DAEMON, &svc_frame);

    let mut chunks = split_into_transport_frames(42, &svc_req);
    assert!(
        chunks.len() >= 4,
        "100 KB payload must split into >= 4 chunks"
    );
    // Reverse chunk arrival order to verify out-of-order reassembly
    chunks.reverse();

    let mut decoder = NoiseFrameDecoder::default();
    let mut assembled = None;
    for (idx, chunk) in chunks.iter().enumerate() {
        let res = decoder.push(chunk).expect("valid chunk");
        if idx + 1 < chunks.len() {
            assert!(res.is_none(), "must wait until all chunks arrive");
        } else {
            assembled = res;
        }
    }

    let assembled = assembled.expect("reassembled payload");
    assert_eq!(assembled, svc_req);

    let decoded_req = decode_service_request_frame(&assembled).expect("decode service request");
    assert_eq!(decoded_req.service_type, SERVICE_DAEMON);
    assert_eq!(decoded_req.stream_id, 42);
    assert_eq!(decoded_req.verb, "POST");
    assert_eq!(decoded_req.path, "/fs/write");
    assert_eq!(decoded_req.body, large_body);
}

#[test]
fn flatten_messages_and_media_prompts_preserve_structure() {
    let req = LlmRequest {
        messages: vec![
            ChatMessage::System {
                content: "Be concise.".to_string(),
            },
            ChatMessage::User {
                content: "Hello!".to_string(),
            },
        ],
        tools: Vec::new(),

        generation: None,
        usage_source: crate::providers::llm::UsageSource::Other,
    };
    let flat = flatten_messages(&req);
    assert!(flat.contains("[System]\nBe concise."));
    assert!(flat.contains("[User]\nHello!"));

    let orch_req = LlmRequest {
        messages: vec![
            ChatMessage::System {
                content: "<!-- base-instructions-version: 1 -->\n# Orchestrator base instructions\n\nTrả lời cuối cùng là văn bản rõ ràng. `completed` chỉ nghĩa là lượt chạy đã kết thúc,\n  không chứng nhận yêu cầu nghiệp vụ đã đạt; hãy nêu rõ phần chưa làm được.\n\nBạn tìm kiếm tổng hợp thông tin sau đó trả lời bằng một tin nhắn\n\n<project_instructions>\n# Wiki Schema — Research Deep-Dive\n</project_instructions>\n\n<available_skills>\n  <skill><id>wiki-taxonomy</id></skill>\n</available_skills>".to_string(),
            },
            ChatMessage::User {
                content: "Tìm thông tin về Chiến tranh Triều Tiên.".to_string(),
            },
        ],
        tools: Vec::new(),

        generation: None,
        usage_source: crate::providers::llm::UsageSource::Other,};
    let orch_flat = flatten_messages(&orch_req);
    assert!(
        !orch_flat.contains("Orchestrator base instructions"),
        "Orchestrator base boilerplate must be stripped for Muse prompt"
    );
    assert!(
        !orch_flat.contains("<project_instructions>"),
        "Wiki project_instructions must be stripped for Muse prompt"
    );
    assert!(
        !orch_flat.contains("<available_skills>"),
        "available_skills XML must be stripped for Muse prompt"
    );
    assert!(
        orch_flat
            .contains("[System]\nBạn tìm kiếm tổng hợp thông tin sau đó trả lời bằng một tin nhắn")
    );
    assert!(orch_flat.contains("[User]\nTìm thông tin về Chiến tranh Triều Tiên."));

    let img_prompt = format_image_prompt("A neon city", 1920, 1080, true);
    assert!(img_prompt.contains("aspect ratio 16:9"));
    assert!(img_prompt.contains("solid, uniform, flat pure-white (#FFFFFF) studio background"));

    let vid_prompt = format_video_prompt("A rocket launch", 1280, 720, 28);
    assert!(vid_prompt.contains("3 sequential ~10-second beats"));
    assert!(vid_prompt.contains("[ALL_MEDIA_ATTACHED]"));
}

#[test]
fn remove_background_to_rgba_png_clears_border_background() {
    let encoded = make_test_rgba_png(16, 16, 4..12);
    let out_bytes = remove_background_to_rgba_png(&encoded).expect("remove background");
    let (w, _h, rgba) = decode_uncompressed_or_simple_png(&out_bytes).expect("decode output png");
    assert_eq!(rgba[3], 0, "corner background must be transparent");
    let center_idx = ((8 * w + 8) * 4 + 3) as usize;
    assert_eq!(
        rgba[center_idx], 255,
        "center foreground must remain opaque"
    );
}
