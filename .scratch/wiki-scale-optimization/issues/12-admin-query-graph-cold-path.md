# 12: Triage cold path của Admin graph `scope=query`

Status: needs-triage
Blocked by: 08
Spec: ../spec.md (user story 7)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#admin-graph-chế-độ-scopequery

## Bằng chứng

- Fixture 5.000 trang wiki, mỗi trang có một liên kết; đo trực tiếp endpoint `/api/admin/knowledge/graph?scope=query&q=needlepoint` sau khi index đã dựng.
- MacBook Pro M1 Pro, macOS 27.0 (aarch64): request đầu với graph cache lạnh 3.347s; request kế tiếp với graph cache nóng 0.054s.
- Benchmark gated trong `crates/vela-server/src/app/admin/knowledge/tests.rs::knowledge_graph_query_scale_benchmark`.

## Cần triage

Xác định có cần giảm cold latency cho query graph trên vault lớn hay không, rồi chọn cách đo/fix nhỏ nhất. Giữ nguyên kết quả, giới hạn node và ranking của endpoint.

## Tiêu chí xong

- [ ] Quyết định có tối ưu cold path hay chấp nhận chi phí dựng graph một lần.
- [ ] Nếu triển khai, đo trước/sau bằng endpoint benchmark và giữ test `scope=query` hiện có PASS.
