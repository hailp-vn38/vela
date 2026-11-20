# 08 — Typed ServerMessage cho downlink

Status: resolved
Type: task
Blocked by: 04

## Bối cảnh
Review mục 3.7.

## Việc cần làm
- Đưa các `serde_json::json!` downlink trong actor vào `protocol::server` dưới dạng kiểu.

## Xong khi
Actor không còn json! cho downlink; protocol tests xanh.

## Comments

- Xong. `protocol/downlink.rs` có `TranscriptFrame` (stt, llm), `TtsFrame` + `DirectSpeechSource`, `TurnStatusFrame`, `ToolStatusFrame`, `SpeakerStatusFrame` và `McpFrame`. Field được khai báo theo thứ tự alphabet để output khớp từng byte với các map `json!` cũ (serde_json không bật `preserve_order`); có 4 test so sánh trực tiếp với `json!`. Actor không còn `json!` nào cho downlink. `json!` còn lại trong `tools/memory.rs` là kết quả tool trả cho LLM, không phải frame gửi client.
