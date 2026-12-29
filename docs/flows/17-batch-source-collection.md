# Thu thập nhiều nguồn và nạp vào Wiki

Flow này xử lý một playlist hoặc nhiều tài liệu: lưu nội dung gốc vào `sources/` theo từng lô nhỏ, rồi Auto-Flow ingest vào `wiki/`. Quyết định thiết kế ở [ADR 0197](../adr/0197-wiki-autoflow-ingest-and-review.md).

## Boundary

- **Vào:** `daily_root` được yêu cầu rõ ràng lưu một playlist hoặc nhiều tài liệu vào `sources/`, hoặc có file mới trong `sources/`.
- **Ra:** nội dung gốc trong `sources/`, các trang trong `wiki/`, và báo cáo số lượng theo từng trạng thái.
- **Không gồm:** phân tích nội dung khi thu thập, chạy phân tán nhiều node, giao diện Admin cho các route mới.

## Sequence

```mermaid
flowchart TD
    A["daily_root nhận playlist"] --> B["source_collector: session mới cho mỗi lô"]
    B --> C["collection_status: còn video nào"]
    C --> D["add_to_sources từng video"]
    D --> E{"Đã có trong sources/?"}
    E -- "Có" --> F["SOURCE_ALREADY_EXISTS, không ghi"]
    E -- "Chưa" --> G["Lưu transcript, cập nhật sổ"]
    F --> H["Báo cáo lô cho daily_root"]
    G --> H
    H -- "REMAINING > 0" --> B
    H -- "Xong" --> I["Task thu thập kết thúc"]
    I --> J["Auto-Flow: mỗi Task một nguồn"]
    J --> K["Ingest nguồn đó"]
    K -- "Còn nguồn" --> J
    K -- "Hàng đợi hết" --> R["wiki_reviewer đối chiếu từng nguồn"]
    R -- "Có lỗi, chưa sửa lần nào" --> S["wiki_ingestor sửa theo lỗi"]
    S --> R
    R -- "Đạt, hoặc đã sửa một lần" --> L["wiki_curator tổng hợp và lint"]
```

## Invariants

- Một video có tối đa một file trong `sources/`, nhận ra theo `video_id`, không theo tên file.
- Nội dung khác nhau không bao giờ ghi đè nhau, kể cả khi dùng `force`.
- `sources/` là sự thật cho nguồn đã lưu; Collection Ledger chỉ giữ những gì `sources/` không thể hiện, như lỗi hoặc không có phụ đề.
- Tool `Mutating` không rõ kết quả không tự chạy lại.
- Auto-Flow chỉ tạo Task khi không còn Task Wiki nào đang chạy, và mỗi Task chỉ làm một nguồn.
- Task kết thúc mà nguồn vẫn dở, hoặc lỗi không do provider, mới tính lỗi cho nguồn.

## Lỗi và cách làm tiếp

| Tình huống | Hành vi |
| --- | --- |
| Bấm Retry trên job thu thập | Task mới đọc `collection_status`; video đã có không bị tải hay ghi lại |
| Server restart | Sổ theo dõi và `sources/` vẫn còn; run được resume theo ADR 0194 |
| Video không có phụ đề | Ghi `no_transcript`, không thử lại, lô chạy tiếp |
| `yt-dlp` lỗi hoặc treo | Mỗi lệnh tối đa 120 giây; ghi `failed`; đủ 3 lần lưu lỗi thì thành `gave_up` |
| Chạm step cap | Task `stopped` với `STEP_LIMIT_REACHED`; cha thấy `incomplete="true"` và giao lô tiếp theo |
| Hết ngân sách | Task `stopped`; dùng Follow-up hoặc Retry để chạy tiếp phần còn lại |
| Ingest dở | Chặng sau chỉ tạo các trang còn thiếu |
| Nguồn lỗi 3 lần | Bị cách ly; hàng đợi và chặng tổng hợp vẫn chạy. Nguồn tự ra khỏi cách ly khi đủ trang hoặc file đổi sau lần lỗi cuối |
| Review còn lỗi sau một lần sửa | Ghi cảnh báo trong log, tổng hợp vẫn chạy ([ADR 0197](../adr/0197-wiki-autoflow-ingest-and-review.md)) |
| Provider lỗi | Không tính lỗi cho nguồn nào; thử lại sau 30 phút |
| Tool ghi không rõ kết quả | Task `interrupted`; Admin đối soát qua API rồi Task chạy tiếp |

## Xử lý nguồn đã có

| Trường hợp | Kết quả |
| --- | --- |
| Cùng `video_id` hoặc cùng `content_sha256`, wiki đã xong | `already_ingested`, không ghi |
| Cùng định danh, wiki chưa xong | `pending_ingest`, không ghi, Auto-Flow làm tiếp |
| Khác `video_id`, transcript giống hệt | `duplicate_of`, không ghi |
| Trùng tên file, khác định danh | Lưu file riêng, không ghi đè |
| Người dùng yêu cầu làm lại | `force=true`: video và nội dung giống hệt ghi lại đúng đường dẫn cũ rồi ingest lại; nội dung đã đổi được lưu thành file riêng |

## Admin API

| Route | Mục đích |
| --- | --- |
| `GET /api/admin/knowledge/quarantined-sources` | Liệt kê nguồn bị cách ly |
| `POST /api/admin/knowledge/quarantined-sources/release` | Đưa một nguồn về hàng đợi, body `{"source_rel_path": "sources/..."}` |
| `POST /api/admin/jobs/{id}/invocations/{invocation_id}/resolve` | Ghi kết luận cho tool bị kẹt, xem bên dưới |

Body của route đối soát:

```json
{ "decision": "no_effect", "evidence": "Đã kiểm tra: không có file nào được ghi" }
```

```json
{
  "decision": "completed",
  "tool_call_id": "call_1",
  "result_text": "Kết quả agent sẽ nhận",
  "evidence": "Đã kiểm tra: file đã được ghi đầy đủ"
}
```

Lấy `invocation_id` và `tool_call_id` từ step tương ứng trong chi tiết Job. Khi tool thuộc subagent, thêm `session_id` bằng `agent_run_id` của step đó.

## Giới hạn

Các giá trị này nằm trong code, không cấu hình được:

| Giá trị | Mức | Ở đâu |
| --- | --- | --- |
| Số lần lỗi trước khi cách ly một nguồn | 3 | `autoflow/mod.rs` |
| Chờ `sources/` ngừng thay đổi trước khi ingest file chép tay | 30 giây | `autoflow/mod.rs` |
| Chờ sau lỗi provider | 30 phút | `autoflow/mod.rs` |
| Số lần lưu lỗi một video trước `gave_up` | 3 | `tools/youtube/report.rs` |

## Test contract

Tất cả nằm trong `crates/vela-server/src/services/task_flow/`, trừ dòng cuối:

- `autoflow/tests/`, `autoflow/plan_tests.rs`: chọn nguồn kế tiếp, ingest dở, cách ly, lỗi provider, review, tổng hợp.
- `autoflow/ledger_tests.rs`: sổ theo dõi qua nhiều playlist và nhiều lần thử.
- `tools/sources/tests/`: chống trùng, không ghi đè.
- `crates/orchestrator/tests/`: step cap, retry theo tiến độ, cha thấy con dừng.
