# 02: `wiki`: module `vault` và `markdown`

Status: ready-for-agent

**What to build:** Lớp file của wiki: đọc, ghi, di chuyển, xóa file trong vault an toàn, khóa vault, revision, sự kiện; và parser Markdown. Chưa có index (ticket 03). `Wiki::builder(..).open()` ở ticket này chỉ mở vault.

Xem spec: [D2](../spec.md#d2-server-dùng-thêm-hàm-tự-do-của-wiki), [D3](../spec.md#d3-ngữ-nghĩa-vault-của-wiki-core-được-giữ). TK §5.1 (`vault`, `markdown`).

**Blocked by:** 01

## Nguồn

| Phần | Lấy từ |
|---|---|
| File ops, cây thư mục, path guard | `llm-wiki-rs/src/fs/{file_ops,tree,path_guard}.rs` |
| Parser, frontmatter, wikilink, chunker | `llm-wiki-rs/src/markdown/{parser,frontmatter,chunker}.rs` |
| `slugify`, `fold_vietnamese`, `sanitize_topic_folder` | `llm-wiki-rs/src/lib.rs` và module chứa chúng (grep) |
| Khóa vault, chế độ chỉ đọc, layout `sources/` + `wiki/` | `crates/wiki-core/src/vault/lifecycle.rs`, `vault/storage.rs` |
| `Revision`, `Change`, `Applied`, `Origin`, `VaultEvent`, `DocPath`, `Scope` | `crates/wiki-core/src/types.rs`, `vault/changes.rs`, `vault/events.rs` |

## Chi tiết

- Cấu trúc:
  ```text
  crates/wiki/src/
    lib.rs            // khai module, re-export API
    config.rs         // WikiConfig::new(root)
    error.rs          // WikiError
    wiki.rs           // Wiki, WikiBuilder, handle files()
    vault/{mod.rs, lock.rs, paths.rs, files.rs, tree.rs, changes.rs, events.rs, tests.rs}
    markdown/{mod.rs, parser.rs, frontmatter.rs, wikilink.rs, chunker.rs, text.rs, tests.rs}
  ```
  Tên file là gợi ý; giữ quy tắc ~300 dòng.
- `WikiConfig::new(root)`: chỉ có các trường server cần. Không đọc env. Đường dẫn index cố định `<root>/.wiki/wiki.sqlite` (dùng ở ticket 03).
- `Wiki::builder(config).open() -> Result<Wiki, WikiError>`: tạo `root` nếu thiếu, canonicalize, từ chối `sources/` hoặc `wiki/` là symlink ra ngoài root, lấy khóa vault. Có khóa → writer. Không có → reader (D3).
- `wiki.files()`: `read`, `write` (kèm `Option<Revision>` mong đợi), `move_file`, `delete`, `tree(scope)`, `exists`. Chống path traversal cho mọi đường dẫn vào (`..`, đường dẫn tuyệt đối, symlink ra ngoài). Reader gọi hàm ghi → `WikiError::ReadOnly`.
- `wiki.subscribe() -> broadcast::Receiver<VaultEvent>` và `wiki.notice_external(paths)`. Ghi của chính process không phát lại khi watcher báo (cơ chế `self_writes`).
- `Wiki::is_writable()`, `Wiki::try_acquire_write()`.
- Dùng `libc`/`flock` cho khóa như wiki-core. Không spawn process.
- Dependency thêm ở ticket này: `libc`, `tokio` (version trực tiếp, feature `sync` cho `broadcast`; không `process`).
- Hàm tự do `pub` ở gốc crate: `slugify`, `fold_vietnamese`, `parse_frontmatter` (D2). Kiểu trả về của `parse_frontmatter` giữ các trường server đang đọc (`raw_yaml`, …; xem `services/memory/fact_file.rs`).
- Ở ticket này `files().write` **chưa** cập nhật index (ticket 03, 04 thêm). Để một điểm móc `pub(crate)` sau khi ghi thành công để ticket sau gắn vào.
- Không giữ API cũ `write_source_file`, `write_wiki_file`, `delete_wiki_file`, `delete_source_file`: một `write`/`delete` theo đường dẫn có tiền tố `sources/` hoặc `wiki/` là đủ. `write_topic_source` (ghi source theo topic folder kèm frontmatter) là thao tác của server Admin, crawl, MCP staging: giữ thành `files().write_topic_source(WriteTopicSource { .. })` vì có ba caller.

## Test

Chuyển các test tương ứng sang `crates/wiki/src/vault/tests.rs`, `markdown/tests.rs` và `crates/wiki/tests/vault_api.rs`:

- Test fs và markdown trong `llm-wiki-rs/tests/integration_tests.rs` (phần không cần index).
- Test vault của `crates/wiki-core/src/tests.rs`: khóa, reader, revision xung đột, sự kiện, path traversal.
- Test inline trong `llm-wiki-rs/src/markdown/*` và `fs/*` (nếu có) chuyển ra file test riêng.

Mỗi test cũ bỏ đi ghi lý do vào Comments.

## Acceptance

- [ ] Hai `Wiki` mở cùng một root trong cùng test: cái đầu `is_writable() == true`, cái sau `false`, cái sau ghi → `ReadOnly`, và không tạo file nào trong vault.
- [ ] `files().write("wiki/../x.md")`, `"/etc/passwd"`, symlink trỏ ra ngoài → lỗi đường dẫn, không ghi.
- [ ] Ghi với `Revision` cũ → lỗi xung đột, file không đổi.
- [ ] `subscribe()` nhận một `VaultEvent` cho mỗi `write`/`move_file`/`delete`.
- [ ] `slugify`, `fold_vietnamese`, `parse_frontmatter` cho cùng kết quả với `llm_wiki` trên các ca test cũ (chép ca test sang).
- [ ] `scripts/agent-test.sh package wiki` xanh; `scripts/check-crate-seams.sh` xanh.

## Comments
