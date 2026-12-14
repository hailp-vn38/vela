# Tối ưu wiki cho vault lớn

Status: implemented; tickets 01–07 and 10 are resolved. Tickets 08 and 09 are implemented and wait only for the full `vela-server` package gate, which stops at an opt-in model test; follow-ups 11 and 12 remain in triage.

Thiết kế chi tiết: `docs/knowledge/wiki-scale-optimization.md`.

## Problem Statement

Khi vault có hàng nghìn file, mọi tool graph và maintain (`backlinks`, `resolve_wikilink`, `wiki_status`, `wiki_lint`, `info`) đều gọi `Corpus::load`, và hàm này đọc rồi parse markdown của toàn bộ vault ở mỗi lần gọi. Auto-flow ingest hàng loạt nên gọi các tool này liên tục. Với khoảng 5.000 file, mỗi lần gọi là đọc hàng chục MB. `lint` còn có bước tìm unlinked mention tốn CPU theo O(trang × entity). Trang Knowledge của admin thì mỗi kết nối SSE lại poll toàn vault mỗi giây, và nạp lại cả cây sau mỗi thao tác.

## Solution

Dùng SQLite index (`.wiki/wiki.sqlite`) làm nguồn chung cho mọi dữ liệu suy ra từ file: link, frontmatter, body, kể cả trang hệ thống. `Corpus::load` chạy `Index::sync()` rồi đọc từ DB, không đọc hay parse file. Unlinked mention dùng FTS5 để lọc ứng viên. Sau đó đo lại; chỉ khi cần mới thêm cache graph trong RAM, với số thế hệ (generation) lưu trong DB để đúng khi `wiki-mcp` và server cùng ghi. Phía admin dùng một vòng kiểm tra chung cho mọi kết nối SSE thay cho mỗi kết nối một vòng poll, và cập nhật cây theo từng path. Tìm kiếm vector chỉ đổi khi số chunk vượt khoảng 100 nghìn.

## User Stories

1. As a agent dùng Knowledge MCP, I want `backlinks`, `resolve_wikilink`, `wiki_status` trả kết quả nhanh trên vault lớn, so that một lượt hội thoại không bị chậm vì đọc toàn vault.
2. As a auto-flow, I want ingest hàng loạt không phải parse lại toàn vault ở mỗi bước, so that job chạy xong trong thời gian hợp lý.
3. As a agent, I want `wiki_lint` chạy được trên vault khoảng 5.000 file, so that tôi bảo trì được vault lớn.
4. As a người dùng sửa vault bằng Obsidian hoặc Git sync, I want graph và maintain thấy ngay thay đổi đó, so that kết quả không cũ.
5. As a người dùng chạy cả `wiki-mcp` và server, I want thay đổi từ process này hiện ở process kia, so that hai bên không lệch nhau.
6. As a Admin, I want trang Knowledge không poll toàn vault mỗi giây cho mỗi tab, so that server không tốn I/O khi để trang mở.
7. As a Admin, I want cây thư mục với hàng nghìn file cuộn mượt và không nạp lại toàn bộ sau mỗi lần sửa, so that trang dùng được với vault lớn.
8. As a maintainer, I want có số đo trước và sau, so that quyết định giai đoạn 2–4 dựa trên dữ liệu.

## Ngoài phạm vi

- Chế độ chỉ đọc (`Wiki` reader) vẫn dựng index trong file tạm và đọc toàn vault mỗi lần mở.
- Không đổi interface công khai của `Wiki`, `Graph`, `Maintain` và các tool MCP.
- ANN index cho vector chỉ làm khi đạt ngưỡng (ticket 11).
