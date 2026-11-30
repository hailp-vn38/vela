# Phát triển

Hướng dẫn cho người đóng góp mã. Quy trình PR và quy tắc chung: [CONTRIBUTING.md](../../CONTRIBUTING.md) và [AGENTS.md](../../AGENTS.md). Cách mở rộng cụ thể: [extending.md](extending.md).

## 1. Môi trường

| Thành phần | Yêu cầu |
| --- | --- |
| Rust | `rust-toolchain.toml` (hiện `1.98.1`, kèm `clippy`, `rustfmt`); edition 2024 |
| Native | C/C++ toolchain, CMake, pkg-config (libopus được bundle) |
| ONNX Runtime | Dynamic library cho provider ONNX local |
| Node.js | 22.12+ cho `apps/admin-web`, `apps/wiki-desktop`, `packages/knowledge-ui` |
| Tùy chọn | Python 3 (scripts), `espeak-ng`, `ffmpeg`, Docker |

Có thể đặt `CARGO_TARGET_DIR` riêng. Sao chép `config.example.toml` thành `config.toml` (đã `.gitignore`) rồi chạy theo [getting-started](../getting-started.md).

## 2. Cấu trúc kho

```text
crates/
  vela-server/   server chính (xem crates/vela-server/README.md)
  web-crawl/     engine crawl thuần
  wiki-core/     Vault Markdown + sync git
  wiki-mcp/      ToolHost MCP + binary wiki-mcp
apps/
  admin-web/     Vela Studio (Vue 3, Vite, Pinia, Tailwind)
  wiki-desktop/  App Tauri (src-tauri nằm ngoài Cargo workspace)
  wiki-obsidian/ Plugin Obsidian (npm riêng, ngoài workspace)
packages/knowledge-ui/   UI Knowledge dùng chung
firmware/esp32/          Client tham chiếu
docs/  prompts/  skills/  scripts/  docker/  benchmarks/  assets/
.scratch/<feature>/      spec và ticket (issue tracker dạng Markdown)
```

Workspace Cargo gồm bốn crate ở `crates/`. `apps/wiki-desktop/src-tauri` bị `exclude` và có `Cargo.lock` riêng. Workspace npm gốc gồm `admin-web`, `wiki-desktop`, `knowledge-ui`; `wiki-obsidian` có lockfile riêng.

Thư viện `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` build từ crates.io. Sửa chúng ở `~/Desktop/project_rust/libs/` theo [mục 7](#7-sửa-thư-viện-ngoài).

## 3. Kiểm thử

**Mọi test và check chạy qua `scripts/agent-test.sh`** (giới hạn log, giữ exit code, lưu log đầy đủ khi lỗi). Không gọi `cargo test` trực tiếp, không in toàn bộ log; khi lỗi, đọc chọn lọc log đã lưu.

| Việc | Lệnh |
| --- | --- |
| Test hẹp theo tên | `scripts/agent-test.sh targeted <bộ-lọc> [crate]` |
| Test theo crate | `scripts/agent-test.sh package [crate]` |
| Check biên dịch | `scripts/agent-test.sh check [crate]` |
| Toàn workspace | `scripts/agent-test.sh full` |
| Format | `scripts/agent-test.sh run -- cargo fmt --all -- --check` |
| Clippy | `scripts/agent-test.sh run -- cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| Web | `scripts/agent-test.sh web test|typecheck|build|e2e` |
| Lệnh khác | `scripts/agent-test.sh run -- <lệnh>` |

Chạy phạm vi hẹp trước, rồi mới `full`. Giữ nguyên kết quả lỗi; không bỏ qua exit code khác 0. Dọn artifact build cũ: `scripts/agent-test.sh prune`.

Các gate cần provider/model/phần cứng/Docker thật là opt-in (feature `qualification-providers`, test `#[ignore]`, `scripts/agent-test.sh run -- bash scripts/compose.sh test run`); kết quả deterministic không chứng minh chúng chạy được. Chiến lược: [testing/00-test-strategy.md](../testing/00-test-strategy.md). Test Python của script nằm ở `scripts/tests/`.

> Lưu ý: [testing/README.md](../testing/README.md) nhắc `scripts/test-module.sh` nhưng file này hiện không có trong `scripts/`; dùng `scripts/agent-test.sh targeted` thay thế.

**CI** (`.github/workflows/ci.yml`): kiểm vị trí SQLx, `cargo fmt --check`, `cargo clippy ... -D warnings`, các nhóm test hẹp (Knowledge Graph, enrollment, admission/protocol, speaker), rồi `cargo test --workspace`. Workflow riêng cho `admin-web`, release và các nhóm khác.

### Kiểm tra ranh giới SQL

`python3 scripts/check-sqlx-placement.py` bảo đảm mã truy vấn production (`query*`, `QueryBuilder`, `raw_sql`) nằm trong `database/`; module `cfg(test)` được kiểm riêng. Chạy qua wrapper khi sửa truy vấn.

## 4. Quy ước mã

- **Đặt tên theo vai trò, không theo vendor/thiết bị** (module, URL, UI); tên vendor chỉ ở bộ chuyển đổi wire format. Dùng đúng thuật ngữ trong [CONTEXT.md](../../CONTEXT.md) và [GLOSSARY.md](../../GLOSSARY.md).
- Thay đổi nhỏ, đúng phạm vi; không refactor hay chỉnh format phần không liên quan. Dọn import/biến mồ côi do chính thay đổi tạo ra.
- Không thêm tính năng, cấu hình hay trừu tượng ngoài yêu cầu.
- Seam nhỏ và sâu: một interface hẹp, nhiều hành vi bên trong (xem skill `codebase-design` nếu dùng). Mỗi seam có adapter thật và adapter giả cho test.
- Không gọi truy vấn DB trong `SessionActor` hay đường audio.
- Lỗi: nhất quán với `ProviderError`, `BrowserError`, `error(request, status, code)` của Admin. Mã lỗi Admin là chuỗi ổn định.
- Bí mật: không log, không `Debug` ra token/cookie; dùng `SecretString`/`zeroize`; metrics chỉ dùng nhãn có giới hạn.
- Migration chỉ đi tiến; mọi thay đổi schema phải qua migration mới ([database-schema](../reference/database-schema.md#5-migration)).
- Quyết định kiến trúc mới thêm ADR ([adr/README.md](../adr/README.md)); đổi hành vi runtime thì cập nhật flow/API/guide trong cùng PR.

## 5. Quy trình làm việc

1. Đọc `CONTEXT.md` và ADR liên quan khu vực định sửa ([docs/agents/domain.md](../agents/domain.md)).
2. Với việc không nhỏ: tạo `.scratch/<feature-slug>/spec.md` và ticket `issues/NN-*.md` ([issue-tracker](../agents/issue-tracker.md), [triage labels](../agents/triage-labels.md)).
3. Viết test trước khi có thể; giữ bước nhỏ với tiêu chí kiểm chứng rõ.
4. Chạy test hẹp → `check` → clippy/format → `full`.
5. Commit `type(scope): mô tả`; mở PR nêu vấn đề, cách giải, cách kiểm chứng và phần chưa kiểm chứng.

## 6. Gỡ lỗi nhanh

- Log: `RUST_LOG=debug`, `VELA_LOG_FORMAT=pretty|json|compact`. Studio → System → Logs lọc theo `session_id`, `turn_id`, `request_id`.
- Benchmark provider: `provider-bench`, `provider-runtime-bench` ([providers](../guides/providers.md#9-benchmark)).
- Tái hiện sự cố WebSocket: [testing/01-ws.md](../testing/01-ws.md), [protocol](../reference/websocket-protocol-v1.md).
- Browser thật: [testing/07-browser.md](../testing/07-browser.md).

## 7. Sửa thư viện ngoài

Áp dụng cho `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` (theo [AGENTS.md](../../AGENTS.md)):

1. Làm trong repo tương ứng dưới `~/Desktop/project_rust/libs/` và test ở đó.
2. Để thử từ server trước khi phát hành, thêm **tạm** `[patch.crates-io]` với `git` và `branch` trỏ nhánh tính năng.
3. Phát hành theo thứ tự `llm-wiki-rs` → `orchestrator-agent` → `orchestrator-flow`.
4. Thay patch bằng phiên bản đã phát hành trước khi merge.

Đọc mã nguồn thư viện trong `~/.cargo/registry/src` khi cần.

## 8. Phát hành

- CI `release.yml` chạy khi push tag `v*`: image Docker đa kiến trúc và ba gói native, kèm checksum ([native-install](../native-install.md#build-gói-ci)).
- Gói trên máy: `scripts/package-release.sh --version v0.1.0`.
- Wiki Desktop macOS: `scripts/release-wiki-desktop-macos.sh` ([release-macos](../wiki-desktop/release-macos.md)).
- Cập nhật [CHANGELOG](../../CHANGELOG.md) trước khi gắn tag.
