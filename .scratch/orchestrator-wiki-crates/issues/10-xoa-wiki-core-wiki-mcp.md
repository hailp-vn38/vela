# 10: Xóa `crates/wiki-core` và `crates/wiki-mcp`

Status: ready-for-agent

**What to build:** Workspace không còn hai crate cũ. Mọi tài liệu và script trỏ tới binary `wiki-mcp` cũ chuyển sang `crates/wiki --features mcp`.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu). TK §2 (quyết định 4), §5.4, §7 bước 2.

**Blocked by:** 07, 09

## Chi tiết

- Trước khi xóa: đối chiếu test. Với mỗi test trong `crates/wiki-core/src/{tests.rs,sync/tests.rs}`, `crates/wiki-mcp/src/tests/*.rs`, `crates/wiki-mcp/tests/stdio.rs`, tìm test tương ứng trong `crates/wiki` hoặc `crates/vela-server` (theo tên hàm hoặc nội dung). Ghi bảng `test cũ → test mới / lý do bỏ` vào Comments. Test nào chưa có chỗ mới và không có lý do bỏ thì chuyển trước, rồi mới xóa.
- Xóa `crates/wiki-core`, `crates/wiki-mcp`; bỏ khỏi `members` trong `Cargo.toml` gốc; bỏ `wiki-core`, `wiki-mcp` khỏi `crates/vela-server/Cargo.toml`.
- `grep -rn "wiki-mcp\|wiki_mcp\|wiki-core\|wiki_core"` toàn repo (trừ `.scratch/`, `CHANGELOG.md`, `docs/adr/` cũ): sửa `docker/`, `compose*.yaml`, `scripts/`, `README.md`, `docs/knowledge/client-agent-wiki-kit/` (lệnh build/cài binary đổi thành `cargo install --path crates/wiki --features mcp`, hoặc `cargo build -p wiki --features mcp --bin wiki-mcp`). Tên binary `wiki-mcp` giữ nguyên.
- Dockerfile nào build binary `wiki-mcp`: đổi lệnh build cho đúng package và feature.
- `Cargo.lock` cập nhật qua build.

## Acceptance

- [ ] `ls crates` không còn `wiki-core`, `wiki-mcp`.
- [ ] Bảng đối chiếu test có trong Comments, không còn dòng "chưa chuyển".
- [ ] `scripts/agent-test.sh full` xanh.
- [ ] `scripts/agent-test.sh run -- cargo build -p wiki --features mcp --bin wiki-mcp` xanh.
- [ ] Nếu repo có lệnh build docker cho knowledge MCP, build thử thành công (hoặc ghi vào Comments vì sao không chạy được trên máy dev).

## Comments
