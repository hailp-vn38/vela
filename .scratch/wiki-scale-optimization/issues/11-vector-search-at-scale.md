# 11: Tìm kiếm vector khi vượt khoảng 100 nghìn chunk

Status: needs-triage
Spec: ../spec.md
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-4-tìm-kiếm-vector-chỉ-khi-cần

Chỉ làm khi một vault thật vượt khoảng 100 nghìn chunk, hoặc khi số đo cho thấy `search/vector.rs` chậm rõ. Trước ngưỡng đó, giữ brute-force.

## Mục tiêu

Tìm kiếm vector ([search/vector.rs](../../../crates/wiki/src/search/vector.rs)) không quét mọi chunk bằng `vec_cosine_sim`.

## Phạm vi (chọn một khi triage)

- Lọc ứng viên bằng FTS hoặc metadata trước rồi mới tính cosine; hoặc
- dùng extension `sqlite-vec` để có ANN index và lượng tử hoá vector (cần xem cách đóng gói extension cho Docker và `wiki-mcp`).

## Tiêu chí xong

- [ ] Có số đo trước và sau trên vault có trên 100 nghìn chunk.
- [ ] Test tìm kiếm hiện có PASS.

## Comments

- Chưa đo vault vượt ngưỡng 100 nghìn chunk; fixture hiện tại có 5.000 file và không chứng minh điều kiện kích hoạt. Giữ nguyên tìm kiếm brute-force cho tới khi có số đo đúng quy mô.
