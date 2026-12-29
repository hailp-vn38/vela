# 12: Triage cold path của Admin graph `scope=query`

Status: resolved
Blocked by: 08
Spec: ../spec.md (user story 7)
Thiết kế: .scratch/wiki-scale-optimization/design.md#admin-graph-chế-độ-scopequery

## Bằng chứng

- Fixture 5.000 trang wiki, mỗi trang có một liên kết; đo trực tiếp endpoint `/api/admin/knowledge/graph?scope=query&q=needlepoint` sau khi index đã dựng.
- MacBook Pro M1 Pro, macOS 27.0 (aarch64): request đầu với graph cache lạnh 3.347s; request kế tiếp với graph cache nóng 0.054s.
- Benchmark gated trong `crates/vela-server/src/app/admin/knowledge/tests.rs::knowledge_graph_query_scale_benchmark`.

## Cần triage

Xác định có cần giảm cold latency cho query graph trên vault lớn hay không, rồi chọn cách đo/fix nhỏ nhất. Giữ nguyên kết quả, giới hạn node và ranking của endpoint.

## Tiêu chí xong

- [x] Quyết định có tối ưu cold path hay chấp nhận chi phí dựng graph một lần.
- [x] Nếu triển khai, đo trước/sau bằng endpoint benchmark và giữ test `scope=query` hiện có PASS.

## Answer

Có tối ưu. Đo từng chặng trong handler: search chỉ ~0.5 ms, gần như toàn bộ thời gian cold nằm trong `graph().data`, gồm hai phần.

1. Benchmark đo sai: bước dựng index trước dùng một `Wiki` thứ hai trên cùng root. `Wiki` đó là reader nên ghi vào index tạm, và request đầu của server phải tự đánh index 5.000 file mới (~2.3 s). Benchmark nay dựng index qua `GET /knowledge/index` của chính server rồi mới đo, và in riêng thời gian đó.
2. `Resolver` quét toàn bộ tài liệu cho mỗi liên kết (O(liên kết × trang)). Nay tra ứng viên qua bảng băm theo tên file, stem và alias rồi áp đúng bộ lọc và thứ tự ưu tiên cũ. Thêm `crates/wiki/src/graph/resolve_tests.rs` khoá thứ tự ưu tiên; các test này PASS cả trước lẫn sau khi đổi.

Kết quả (5.000 trang, M1 Pro, build debug): request cold `scope=query` 1.161 s → 0.105 s; `graph().data` cold 1.166 s → 0.086 s; `backlinks` cold 1.291 s → 0.084 s; `lint` 1.216 s → 0.220 s. Chi tiết: .scratch/wiki-scale-optimization/design.md#admin-graph-chế-độ-scopequery.

Kiểm tra: `package wiki` PASS, `targeted admin::knowledge vela-server` PASS (57), clippy `wiki` sạch.
