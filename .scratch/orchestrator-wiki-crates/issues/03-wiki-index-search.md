# 03: `wiki`: module `index`, `search` và port `EmbeddingProvider`

Status: resolved

**What to build:** Index SQLite `wiki.sqlite` build từ vault (FTS, vector, metadata), tìm kiếm một hàm ba chế độ, port embedder. `open()` đồng bộ index FTS; `files().write` tự cập nhật index của file vừa ghi.

Xem spec: [D1](../spec.md#d1-migration-0001-sửa-được-cho-tới-ticket-27) (đoạn `INDEX_SCHEMA_VERSION`), [D3](../spec.md#d3-ngữ-nghĩa-vault-của-wiki-core-được-giữ). TK §3.3 (bảng `wiki`), §5.1 (`index`), §5.2 (interface `open()`, `rusqlite`, bỏ `llm_cache`).

**Blocked by:** 02

## Nguồn

| Phần | Lấy từ |
|---|---|
| Schema, scalar function tự đăng ký | `llm-wiki-rs/src/db/schema.rs` |
| Index store, filter SQL | `llm-wiki-rs/src/db/{index_store,filter_sql}.rs` (1.4k dòng, phải tách) |
| FTS, vector, metadata, RRF | `llm-wiki-rs/src/search/{fts,vector,metadata,rrf,mod}.rs` |
| `LocalNgramEmbedder`, trait embedder | grep `LocalNgramEmbedder`, `EmbeddingProvider` trong `llm-wiki-rs/src` |
| Index riêng của reader | `crates/wiki-core/src/vault/lifecycle.rs::open_engine` |

## Chi tiết

- Dependency: `rusqlite` (feature `bundled` như llm-wiki-rs), `tempfile` (index của reader). Không dùng sqlx.
- File index `<root>/.wiki/wiki.sqlite`. Reader (không giữ khóa vault) index vào file tạm trong `tempfile::TempDir`, xóa khi `Wiki` drop (D3).
- `INDEX_SCHEMA_VERSION: u32` lưu trong bảng `meta` (hoặc `PRAGMA user_version`). Khác version → xóa file index, tạo lại, build lại từ vault.
- Bỏ bảng `llm_cache`. Bỏ `RerankProvider` và mọi chỗ gọi nó.
- Port:
  ```rust
  pub trait EmbeddingProvider: Send + Sync {
      fn id(&self) -> &str;          // đổi id → coi mọi vector là cũ
      fn dimensions(&self) -> usize;
      fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError>;
  }
  ```
  Giữ chữ ký đồng bộ như llm-wiki-rs nếu bản cũ đồng bộ. Hai adapter: `LocalNgramEmbedder` (trong crate, mặc định khi builder không gọi `.embedder`) và embedder giả trong `test-support`. Server hiện không cài embedder nào khác (không có chỗ gọi `with_embedder` trong `crates/vela-server/src`), nên server dùng mặc định.
- `open()` (TK §5.2): mở vault (ticket 02), tạo schema nếu trống, đồng bộ FTS cho file đổi (so mtime + hash như `sync_index` cũ). **Không** gọi embedder. Embedder lỗi không làm `open()` lỗi.
- `wiki.search().run(&SearchQuery, SearchMode) -> Result<Vec<Hit>, WikiError>`, `SearchMode::{Hybrid, Lex, Vec}`. Thay `search_lex`, `search_vec`, `query`. `SearchQuery` gồm text, limit, filter metadata, collection scope (thay `HybridQueryRequest`, `CollectionScope`). `Vec`/`Hybrid` chỉ dùng chunk đã có vector.
- `pub(crate) fn embed_pending()` để ticket 04 gọi trong `maintain().refresh()`.
- Gắn vào điểm móc của ticket 02: sau `write`/`move_file`/`delete` thành công, cập nhật FTS của đúng file đó (không quét cả vault).
- `notice_external(paths)` (spec D13): với mỗi đường dẫn, đọc lại file và cập nhật FTS của nó, hoặc xóa dòng index nếu file không còn; rồi phát `VaultEvent` như ticket 02. Không quét cả vault.
- Metadata discovery (`discover_metadata`, `set_path_context`, `list_path_contexts`): giữ nếu catalog tool `wiki_metadata` cần (ticket 06 quyết định). Ở đây giữ ở `pub(crate)`.

## Test

- Chuyển test index/search trong `llm-wiki-rs/tests/integration_tests.rs` và test inline ở `db/`, `search/` ra `crates/wiki/src/index/tests.rs`, `search/tests.rs`.
- Embedder giả trong `test-support` (`#[cfg(any(test, feature = "test-support"))]`): trả vector cố định, đếm số lần gọi, có chế độ trả lỗi.

## Acceptance

- [x] `open_does_not_call_embedder`: `open()` với embedder giả đếm 0 lần gọi; embedder giả ở chế độ lỗi thì `open()` vẫn `Ok`.
- [x] `open_syncs_only_changed_files`: mở lần hai không đổi file thì không ghi lại dòng FTS nào (đếm bằng hook test hoặc `changes()` của SQLite).
- [x] `write_updates_index_of_that_file`: `files().write` rồi `search().run(.., Lex)` thấy nội dung mới, không cần gọi gì thêm.
- [x] `schema_version_mismatch_rebuilds`: đổi version trong file index → `open()` build lại, tìm kiếm vẫn đúng.
- [x] `reader_never_writes_vault`: reader `open()` xong, `<root>/.wiki/` không có file mới.
- [x] `Hybrid` trước khi embed: chỉ trả kết quả lex, không lỗi.
- [x] `notice_external_reindexes_changed_paths`: ghi file thẳng vào đĩa (không qua `files()`), gọi `notice_external([path])` → `search().run(.., Lex)` thấy nội dung mới; xóa file trên đĩa rồi gọi lại → không còn kết quả.
- [x] `scripts/agent-test.sh package wiki` xanh.

## Comments

- Review fix (2026-12-06): khôi phục file ticket (commit 639abc0a làm rỗng nhầm). Test `knowledge_search_evaluates_real_vault_ranking_and_noise_filtering` (vault thật) lộ ra chênh ranking so với llm-wiki-rs; đã chuyển: lex chạy AND trước rồi OR, lọc độ phủ từ ≥ 0.6; hybrid bỏ vector khi embedder không ngữ nghĩa (`EmbeddingProvider::is_semantic`, `LocalNgramEmbedder` = false); vector floor 0.535; RRF trọng số lex ×2, thưởng top-1/top-2-3, bỏ hit chỉ-vector < 0.565; snippet chọn dòng khớp nhiều từ nhất. `Wiki::embed_pending` thành `#[cfg(test)]` (production đi qua `maintain().refresh()`).

## Answer

Added `wiki` modules `index` (schema, store, sync, embed_pending), `search` (lex, vector, RRF, `SearchQuery`/`SearchMode`/`Hit`), `embed` (`EmbeddingProvider`, `EmbedError`, `LocalNgramEmbedder`) and `test_support::FakeEmbedder`. `Wiki::search()`, `WikiBuilder::embedder()`, and the vault change hook (`Vault::set_change_hook`) update FTS for the written/moved/deleted/externally-noticed paths only. Index version is `PRAGMA user_version` (`INDEX_SCHEMA_VERSION = 1`); readers index into a `TempDir`. Deviations: metadata filter is a list of `(key, value)` equality pairs (no filter AST); `discover_metadata`/`path_contexts` and graph tables are not ported (left to later tickets); `Wiki::embed_pending` is `pub(crate)` for ticket 04. Tests: `scripts/agent-test.sh package wiki`.
