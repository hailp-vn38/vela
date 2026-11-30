# Wiki Desktop

App macOS (Tauri 2) để đọc, viết, tìm kiếm Wiki với giao diện giống trang Knowledge của Vela Studio. Chạy **độc lập**, không cần `vela-server` hay Docker. App có MCP server riêng để agent (Claude Desktop/Code, Cursor, Vela) đọc/ghi cùng vault.

Thiết kế và quyết định: [docs/wiki-desktop/](../../docs/wiki-desktop/README.md). Khái niệm Wiki: [docs/guides/knowledge-wiki.md](../../docs/guides/knowledge-wiki.md).

## Kiến trúc ngắn

```text
apps/wiki-desktop
 ├─ src/                 UI Vue; dùng @vela/knowledge-ui qua seam KnowledgeBackend (tauriBackend.ts)
 └─ src-tauri/           Rust: lệnh Tauri, MCP HTTP (rmcp) trên 127.0.0.1, watcher, đồng bộ git
       └─ wiki-core::Vault   (crates/wiki-core)  ← một process sở hữu vault
       └─ wiki-mcp::ToolHost (crates/wiki-mcp)   ← bộ tool MCP
 sidecar: binaries/wiki-mcp    chế độ stdio, chuyển tiếp tới MCP của app hoặc đọc trực tiếp vault
```

- **Một process ghi vault.** Khi app mở, chỉ app ghi; sidecar `wiki-mcp` chuyển request sang app, hoặc dùng trực tiếp vault nếu app không chạy.
- Lõi Wiki là `llm-wiki-rs` (`WikiEngine`) chạy trong process của app.

## Lệnh Tauri

`vault_open`, `vault_pick`, `vault_session`, `vault_tree`, `vault_read`, `vault_search`, `vault_graph`, `vault_status`, `vault_is_writable`, `vault_apply`, `sync_status`, `sync_configuration`, `sync_now`, `sync_configure`, `sync_disable`, `window_new`, `mcp_info`, `mcp_set_allow_write`, `mcp_set_port`, `mcp_rotate_token`, `mcp_claude_config_preview`, `mcp_claude_config_install`.

Cài đặt MCP cho Claude Desktop: app xem trước (`mcp_claude_config_preview`) rồi ghi (`mcp_claude_config_install`) khi bạn đồng ý, trỏ tới `Wiki.app/Contents/MacOS/wiki-mcp`.

## Phát triển

Yêu cầu: Node.js 22.12+, Rust theo `rust-toolchain.toml`, Xcode Command Line Tools. Package nằm trong npm workspace gốc.

```bash
npm ci                                              # từ thư mục gốc repo
npm run dev --workspace @vela/wiki-desktop          # chỉ UI, http://127.0.0.1:5174
npm run tauri --workspace @vela/wiki-desktop -- dev # app Tauri đầy đủ
```

`src-tauri` **nằm ngoài** Cargo workspace gốc (`exclude` trong `Cargo.toml`), có `Cargo.lock` riêng.

Kiểm tra (qua wrapper, không gọi trực tiếp):

```bash
scripts/agent-test.sh run -- npm --workspace @vela/wiki-desktop test
scripts/agent-test.sh run -- npm --workspace @vela/wiki-desktop run typecheck
```

## Phát hành macOS

`scripts/release-wiki-desktop-macos.sh` dựng app và sidecar universal (arm64 + x86_64), ký Developer ID với hardened runtime, notarize, staple và kiểm Gatekeeper. Cần signing identity và notary profile; xem [release-macos.md](../../docs/wiki-desktop/release-macos.md). Bundle identifier mặc định `com.vela.wikidesktop`. DMG ra ở `output/wiki-desktop/`.

## Đồng bộ git

Đồng bộ vault lên repo git (mặc định private) bằng `git` CLI của hệ thống, dùng credential git sẵn có; xung đột giữ cả hai bản. Xem [git-sync.md](../../docs/wiki-desktop/git-sync.md).

## Trạng thái

Đã có shell Tauri, MCP server, watcher, đồng bộ git và script phát hành. Chưa kiểm chứng trên máy sạch và Claude Desktop thật theo gate thủ công trong tài liệu phát hành.
