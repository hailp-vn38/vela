# wiki-core

Module sâu `Vault`: đường duy nhất để `wiki-mcp` và `vela-server` đọc/ghi vault Markdown. Bọc `llm_wiki::WikiEngine` (từ `llm-wiki-rs`) để quy trình ghi (CAS theo revision, khóa ghi, đồng bộ index) nằm ở một chỗ. Thiết kế: [docs/archive/wiki-desktop/core.md](../../docs/archive/wiki-desktop/core.md) (lưu trữ).

## Interface

```rust
let vault = Vault::open(VaultConfig { .. })?;       // mở hoặc tạo, đồng bộ index nếu cũ

vault.tree(Scope::All)?;                            // Scope: Raw | Wiki | All
vault.read(&path, ReadWindow)?;
vault.search(SearchQuery)?;
vault.graph(None)?;
vault.status()?;
vault.apply(Change::Write { path, content, expect })?; // Write | Patch | Move | Delete
let mut rx = vault.subscribe();                     // broadcast VaultEvent
```

- Đọc chạy song song, không giữ khóa ghi; ghi tuần tự hóa nội bộ, mỗi `apply` là một thao tác trọn vẹn.
- Một process sở hữu vault: advisory lock (`flock`) trên `.wiki.lock`.
- Kiểu dữ liệu ở `types.rs` (`DocPath`, `Change`, `Revision`, `VaultEvent`, `VaultError`...).

## Đồng bộ git (`sync`)

`VaultSync` chạy commit → fetch → merge → push bằng `git` CLI, chỉ khi process giữ lock. Xung đột giữ cả hai bản, không bao giờ dừng ở merge dở. Kiểu chính: `SyncConfig`, `SyncStatus`, `SyncReport`, `SyncError`, `GitAuth`, `GitAuthor`. Xem [git-sync.md](../../docs/archive/wiki-desktop/git-sync.md) (lưu trữ) và [docs/api/knowledge-git-sync.md](../../docs/api/knowledge-git-sync.md).

## Test

```bash
scripts/agent-test.sh targeted vault wiki-core
```

`test_support` (chỉ test) dựng vault tạm. Phụ thuộc `llm-wiki-rs` từ crates.io.
