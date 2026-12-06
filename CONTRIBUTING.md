# Đóng góp

Cảm ơn bạn đã đóng góp. Bắt đầu bằng [Getting started](docs/getting-started.md) và [Kiến trúc](docs/architecture.md). Thuật ngữ dùng trong mã và tài liệu nằm ở [CONTEXT.md](CONTEXT.md) và [GLOSSARY.md](GLOSSARY.md); dùng đúng thuật ngữ đó khi đặt tên.

## Nguyên tắc

- Thay đổi nhỏ, đúng phạm vi: mỗi dòng đổi phải gắn với mục tiêu của PR. Không refactor hay chỉnh format phần không liên quan ([AGENTS.md](AGENTS.md)).
- Đặt tên theo vai trò, không theo vendor hay thiết bị cụ thể (module, URL, UI).
- Quyết định kiến trúc mới thì thêm ADR vào `docs/adr/` (số kế tiếp); đổi hành vi runtime thì cập nhật flow/API doc tương ứng trong cùng PR.

## Môi trường

Rust theo `rust-toolchain.toml`, Node.js 22.12+ cho Studio. Thư viện `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` build từ crates.io. Để sửa chúng, làm trong repo tương ứng ở `~/Desktop/project_rust/libs/`, thử từ server bằng `[patch.crates-io]` tạm thời, publish theo thứ tự `llm-wiki-rs` → `orchestrator-agent` → `orchestrator-flow`, rồi gỡ patch trước khi merge.

## Kiểm thử

Chạy mọi test và check qua `scripts/agent-test.sh`, không gọi `cargo test` trực tiếp. Chạy phạm vi hẹp trước:

```bash
scripts/agent-test.sh targeted <bộ-lọc> [crate]
scripts/agent-test.sh check
scripts/agent-test.sh run -- cargo fmt --all -- --check
scripts/agent-test.sh run -- cargo clippy --workspace --all-targets --all-features -- -D warnings
scripts/agent-test.sh full
scripts/agent-test.sh web test
scripts/check-crate-seams.sh
```

`scripts/check-crate-seams.sh` kiểm tra ràng buộc seam của `crates/orchestrator` và `crates/wiki` (không env, không spawn process, không axum, không tokio `process`); chạy tay trước khi mở PR đụng hai crate này.

Không bỏ qua exit code khác 0. Test lỗi thì xem log đã lưu, đừng dán toàn bộ log vào PR. Gate cần model/provider thật, thiết bị hay Docker là opt-in; kết quả deterministic không chứng minh các thứ đó hoạt động ([chiến lược test](docs/testing/00-test-strategy.md)).

## Quy trình

1. Tạo nhánh từ `main` (ví dụ `feat/...`, `fix/...`).
2. Viết test trước cho bug hoặc tính năng khi có thể.
3. Commit theo kiểu `type(scope): mô tả` (ví dụ `fix(browser): send session cookies without expires`).
4. Mở PR mô tả vấn đề, cách giải quyết, cách đã kiểm tra, và phần chưa kiểm chứng.

Issue được theo dõi bằng file Markdown trong `.scratch/<feature-slug>/`, xem [docs/agents/issue-tracker.md](docs/agents/issue-tracker.md) và [triage labels](docs/agents/triage-labels.md).

## Bảo mật

Không commit `config.toml`, secrets hay khóa. Lỗ hổng: xem [SECURITY.md](SECURITY.md).
