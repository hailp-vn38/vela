# 02: Bỏ vòng O(n²) khi `Index::sync` dò file đã xoá

Status: resolved
Spec: ../spec.md (user stories 1, 2)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 6)

## Mục tiêu

`Index::sync` ([index/sync.rs](../../../crates/wiki/src/index/sync.rs)) đang dò file đã xoá bằng `stored.keys()` × `on_disk.iter().any(...)`. Đổi sang tra `HashSet` các path trên đĩa.

## Phạm vi

- Chỉ sửa `crates/wiki/src/index/sync.rs`. Hành vi giữ nguyên.

## Tiêu chí xong

- [x] Test trong `index/tests.rs`: xoá một file trên đĩa rồi sync thì dòng của file đó mất khỏi `documents`; các file khác giữ nguyên (thêm test nếu chưa có).
- [x] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- `scripts/agent-test.sh targeted sync_removes_deleted_documents_and_preserves_remaining_documents wiki` PASS (1 passed).
- `scripts/agent-test.sh package wiki` PASS (13 passed; test target rỗng cũng PASS).
- `scripts/agent-test.sh run -- cargo fmt --all -- --check` và `scripts/agent-test.sh run -- git diff --check` PASS.
