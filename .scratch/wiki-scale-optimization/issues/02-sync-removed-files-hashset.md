# 02: Bỏ vòng O(n²) khi `Index::sync` dò file đã xoá

Status: ready-for-agent
Spec: ../spec.md (user stories 1, 2)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 6)

## Mục tiêu

`Index::sync` ([index/sync.rs](../../../crates/wiki/src/index/sync.rs)) đang dò file đã xoá bằng `stored.keys()` × `on_disk.iter().any(...)`. Đổi sang tra `HashSet` các path trên đĩa.

## Phạm vi

- Chỉ sửa `crates/wiki/src/index/sync.rs`. Hành vi giữ nguyên.

## Tiêu chí xong

- [ ] Test trong `index/tests.rs`: xoá một file trên đĩa rồi sync thì dòng của file đó mất khỏi `documents`; các file khác giữ nguyên (thêm test nếu chưa có).
- [ ] `scripts/agent-test.sh` cho `wiki` PASS.
