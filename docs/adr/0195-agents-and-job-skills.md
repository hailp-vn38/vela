# ADR 0195 — Agent nền và Job Skill do Admin quản lý

Status: Chấp nhận, đang áp dụng.
Gom từ: 0128, 0129, 0137, 0142, 0143, 0144.

## Quyết định

### Agent

1. Có Root agent và Sub-Agent dựng sẵn, cộng Sub-Agent do Admin tạo. Mặc định của bản dựng sẵn nằm trong code (`crates/vela-server/prompts/`), luôn khôi phục được và không xóa được.
2. Sub-Agent tự tạo thuộc nhóm `daily` hoặc `wiki`, chỉ được dùng tool của nhóm đó, và không tham gia Auto-Flow.
3. Prompt đưa vào runtime bằng chuỗi. Thay đổi áp dụng ngay, không restart và không ảnh hưởng lượt đang chạy.

### Skill

4. File `skills/<id>/SKILL.md` là nguồn duy nhất. Không có bản sao trong SQLite. 12 skill dựng sẵn được nhúng trong binary để gieo và khôi phục.
5. Orchestrator là nơi duy nhất quét thư mục skill, theo cách khoan dung: mục hỏng bị bỏ qua kèm lý do, không làm server dừng.
6. Skill dựng sẵn được nâng cấp khi Admin chưa sửa. Bản đã sửa được giữ nguyên và web báo có bản mới.
7. Skill dựng sẵn không xóa được. Xóa skill tự tạo thì gỡ nó khỏi mọi agent.
8. Skill bắt buộc được ghép thẳng vào prompt, danh sách cố định trong code:
   - `wiki_ingestor`: `wiki-ingest`, `wiki-taxonomy`, `wiki-page-format`
   - `wiki_curator`: `wiki-lint`, `wiki-query`

   Admin sửa được nội dung, không bỏ gán được.
9. Skill không cấp quyền. `requires_tools` chỉ để web cảnh báo khi agent thiếu tool.

## Lựa chọn đã loại

- Luôn ghi đè skill dựng sẵn lúc khởi động: mất chỉnh sửa của Admin.
- Quét nghiêm ngặt: một file hướng dẫn hỏng làm mất cả Voice.

## Hệ quả

- Skill bắt buộc làm prompt dài hơn, nhưng không mất khi session bị nén và không tốn lượt để nạp.
