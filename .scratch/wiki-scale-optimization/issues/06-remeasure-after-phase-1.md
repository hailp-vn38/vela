# 06: Đo lại sau giai đoạn 1 và quyết định giai đoạn 2

Status: resolved
Blocked by: 01, 04, 05
Spec: ../spec.md (user story 8)
Thiết kế: .scratch/wiki-scale-optimization/design.md#thứ-tự-đề-xuất

## Mục tiêu

Biết giai đoạn 2 (cache graph) có cần không.

## Phạm vi

- Chạy lại test đo của ticket 01 và ghi cột "sau giai đoạn 1" vào bảng số đo trong tài liệu.
- Ghi một dòng kết luận: dựng graph (`graph().data`, `backlinks`) còn chiếm bao nhiêu trong thời gian gọi tool, và có nên làm ticket 07 không.
- Nếu không làm: đặt ticket 07 thành `wontfix`, kèm lý do dưới `## Comments`. Nếu làm: đặt `ready-for-agent`.

## Tiêu chí xong

- [x] Bảng số đo có hai cột trước/sau.
- [x] Ticket 07 đã được chuyển trạng thái.

## Comments

- Chạy lại `WIKI_SCALE_BENCH=1 scripts/agent-test.sh run -- bash -o pipefail -c 'cargo test --quiet -p wiki --test scale_benchmark -- --nocapture | tee /tmp/wiki-scale-benchmark-after-stage1-ticket06.log'` trên cùng fixture 5.000 file.
- Kết quả: first_open=1.799s, second_open=0.024s, graph_data=1.085s, backlinks=1.078s, status=0.055s, lint=1.227s.
- Graph data và backlinks còn khoảng 1.08s, xấp xỉ 20 lần status; cache graph có khả năng giảm chi phí dựng lại nên ticket 07 được mở cho agent.
