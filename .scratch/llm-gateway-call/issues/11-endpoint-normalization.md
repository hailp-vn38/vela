# 11 — Chuẩn hoá endpoint lúc load config

Status: resolved
Type: task
Blocked by: 06

## Bối cảnh

Mục 8 của tài liệu thiết kế. `resolve_endpoint_for` chạy mỗi request và chứa heuristic URL legacy: URL OpenAI cũ cho Codex, URL Gemini/OpenAI cũ cho Gemini, URL mặc định của vendor khác.

## Việc cần làm

1. Chuyển các heuristic vào bước validate/normalize `LlmGatewayConfig` (`providers/llm/gateway/config.rs`) và `from_openai_config`: URL legacy hoặc URL mặc định của vendor khác thành `base_url = None`.
2. Lúc chạy: `endpoint = cfg.base_url.unwrap_or(vendor.default_base_url())`.
3. Xoá `resolve_endpoint_for`.

## Acceptance

- [x] Test bảng cho bước normalize, phủ mọi nhánh của `resolve_endpoint_for` cũ.
- [x] Config đã lưu trong DB với URL legacy vẫn gọi tới URL mặc định của vendor (test qua `database_loader`).

## Comments

- Implementation: `LlmGatewayConfig::normalize_endpoint` clears Codex/Gemini legacy URLs for the applicable pool bindings and defaults belonging to another vendor. Gateway-bound OpenAI configs and provider configs use the same normalization; chat and vision select the normalized override or the lease vendor default. `resolve_endpoint_for` was removed. The database-loader regression materializes a persisted legacy Codex row and verifies its canonical config resolves to the current Codex default.
- Tests via `scripts/agent-test.sh`: normalization table 1 passed, 0 failed/ignored (1050 filtered); database-loader regression 1 passed, 0 failed/ignored (1050 filtered); Gateway provider suite 123 passed, 0 failed, 2 ignored (926 filtered).
- Checks via `scripts/agent-test.sh`: `check vela-server` PASS (47s); `cargo fmt --all` PASS and format check PASS (2s); `cargo clippy -p vela-server --all-targets -- -D warnings` PASS (53s); `git diff --check` PASS. `rg resolve_endpoint_for crates/vela-server/src` returned no matches.
- Iteration evidence: the first normalization-selector compile failed on a borrowed config value; the first fix exposed a moved-value error in the provider struct initializer. Calculating tags before the initializer fixed both, and the selector then passed. The first fmt check found formatting diffs; formatter and final fmt check passed.
- Lúc ticket riêng kết thúc, `package vela-server` và `full` còn NOT_RUN; cả hai đã PASS trước khi resolve ở final integration gate bên dưới.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
