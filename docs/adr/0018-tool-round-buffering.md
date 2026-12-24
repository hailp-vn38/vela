# ADR 0018 — Tool-capable LLM round phải buffer trước TTS

## Status
Accepted

Khi LLM request có LLM-visible Tool, server buffer prose và tool call đến hết round. Round có tool call không được TTS; server chỉ synthesize final round không có tool call sau khi tool result đã quay lại model. Điều này hy sinh token-to-TTS streaming cho tool turn để không phát lời dẫn hoặc kết quả chưa đúng.

## Sửa đổi 2026-12-24

- Trong lúc round còn buffer, server synthesize trước **segment đầu tiên** nhưng giữ lại: không gửi text, không phát audio. Round kết thúc không có tool call thì phát ngay; có tool call thì hủy segment đó. Điều kiện gốc không đổi: người dùng không bao giờ nghe lời dẫn của round có tool call. Cái giá là tối đa một segment TTS bỏ đi mỗi round có tool.
- Playback bắt đầu khi segment đầu tiên xong và có ít nhất 720 ms audio, thay vì chờ hàng đợi segment trống.
