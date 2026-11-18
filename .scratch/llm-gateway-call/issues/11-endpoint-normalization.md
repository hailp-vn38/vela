# 11 — Chuẩn hoá endpoint lúc load config

Status: ready-for-agent
Type: task
Blocked by: 06

## Bối cảnh

Mục 8 của tài liệu thiết kế. `resolve_endpoint_for` chạy mỗi request và chứa heuristic URL legacy: URL OpenAI cũ cho Codex, URL Gemini/OpenAI cũ cho Gemini, URL mặc định của vendor khác.

## Việc cần làm

1. Chuyển các heuristic vào bước validate/normalize `LlmGatewayConfig` (`providers/llm/gateway/config.rs`) và `from_openai_config`: URL legacy hoặc URL mặc định của vendor khác thành `base_url = None`.
2. Lúc chạy: `endpoint = cfg.base_url.unwrap_or(vendor.default_base_url())`.
3. Xoá `resolve_endpoint_for`.

## Acceptance

- [ ] Test bảng cho bước normalize, phủ mọi nhánh của `resolve_endpoint_for` cũ.
- [ ] Config đã lưu trong DB với URL legacy vẫn gọi tới URL mặc định của vendor (test qua `database_loader`).

## Comments
