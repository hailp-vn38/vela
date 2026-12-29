# Tác vụ nền (Jobs), Task Recipes và Skills

Jobs là công việc chạy ngoài lượt hội thoại: nghiên cứu, thu thập nguồn, báo cáo, biên soạn Wiki, nhắc việc. Chúng tiếp tục chạy độc lập với Voice Session hay request Admin đã tạo chúng. Nền tảng: [ADR 0194](../adr/0194-background-tasks-orchestrator.md), [Flow 16](../flows/16-task-flow-multi-kind-artifacts.md).

## 1. Mô hình

| Khái niệm | Ý nghĩa |
| --- | --- |
| Task (Job) | Một yêu cầu công việc có cây thực thi, trạng thái và artifacts. Studio gọi là Job |
| `daily_root` | Flow điều phối tác vụ tương tác: nghiên cứu, thu thập, staging, báo cáo, reminders |
| `wiki_root` | Flow biên soạn/duy trì Wiki từ Markdown mới trong `sources/` (Wiki Auto-Flow) |
| Sub-Agent | Agent con do Root giao việc; danh mục do Admin quản lý, không có danh sách cố định |
| Skill | Hướng dẫn Markdown (`SKILL.md`) nạp cho agent khi cần |
| Task Recipe | Quy trình cố định do server định nghĩa, thay cho agent loop khi các bước đã biết trước |
| Artifact | Đầu ra của Task: báo cáo Markdown, ảnh, video, âm thanh, dữ liệu; lưu trong ArtifactStore |
| Follow-up | Yêu cầu mới trên Task đã có, có ngân sách mới |

Crate `orchestrator` sở hữu `orchestrator.db` và `owner.lock`: **chỉ một process** được chạy trên cùng `store_dir`.

## 2. Bật và cấu hình

Bật *Agent nền* ở **Hệ thống → Cài đặt hệ thống** (cần khởi động lại) và có một LLM. Agent nền dùng LLM chọn ở Jobs → Settings; chưa chọn thì dùng LLM mặc định của server ([providers](providers.md)):

```toml
[orchestrator]
skills_dir = "skills"
default_timezone = "Asia/Ho_Chi_Minh"
max_concurrent_root_runs = 4
```

Mọi khóa: [configuration.md](../reference/configuration.md#orchestrator). Công cụ cần thứ bên ngoài: YouTube cần `yt-dlp`; media cần `ffmpeg`; backend ảnh/video, ASR/TTS và CLI ngoài phải được chuẩn bị riêng (image Docker production có sẵn yt-dlp, FFmpeg, Deno).

## 3. Tạo và theo dõi Job

**Studio → Jobs → Tạo job.** Hai kiểu: **Tự do** (mô tả bằng lời, Root tự điều phối) hoặc **Recipe** (form dựng từ `params_schema`).

| Việc | API |
| --- | --- |
| Tạo, liệt kê | `POST/GET /jobs` |
| Chi tiết, sự kiện, lịch sử | `GET /jobs/{id}`, `/events`, `/history` |
| Gửi follow-up | `POST /jobs/{id}/followup` |
| Hủy, tiếp tục, thử lại | `POST /jobs/{id}/{cancel,resume,retry}` |
| Giải quyết yêu cầu duyệt tool | `POST /jobs/{id}/invocations/{invocation_id}/resolve` |
| Artifacts | `GET /artifacts`, `/jobs/{id}/artifacts/{artifact_id}` |
| Xóa (chỉ Admin) | `DELETE /jobs/{id}`, `POST /jobs/batch-delete` |
| Luồng trực tiếp | `GET /jobs/stream` (SSE) |

Từ giọng nói, agent dùng các builtin `task_create`, `task_followup`, `task_list`, `task_detail`, `task_cancel` (phạm vi theo Device và Agent của phiên). Xóa task vẫn là việc của Admin. Lịch sử hiển thị: [Flow 09](../flows/09-agent-job-web-timeline.md).

## 4. Độ bền, chờ và ngân sách

- Trạng thái Task và Agent Run lưu bền; restart không làm mất công việc.
- Retry/restart **không đặt lại ngân sách** của cùng một turn. Tool có tác dụng phụ chưa rõ kết quả không bị chạy lại mù; tool Resumable đối soát từ journal.
- Follow-up là yêu cầu mới với ngân sách mới. Task hết ngân sách chuyển `stopped` và giữ kết quả từng phần.
- Run chờ (retry hoặc chờ người dùng) được lưu bền.
- Task nguồn Voice có ngân sách ngắn (năm phút); công việc dài nên tạo từ Studio/API.

Tham khảo: [ADR 0194](../adr/0194-background-tasks-orchestrator.md).

## 5. Task Recipes

Recipe là quy trình **do server định nghĩa trong code**, không do LLM hay Admin sinh ra ([ADR 0194](../adr/0194-background-tasks-orchestrator.md)). Rust giữ thứ tự bước; LLM chỉ làm bước cần phán đoán. Lợi ích: lặp lại ổn định, ít token, không chạm step cap giữa chừng.

- Hai loại bước: **Tool Step** (gọi tool trực tiếp) và **Agent Step** (giao một Sub-Agent với prompt dựng từ template).
- Recipe được ghim phiên bản (`<recipe_id>@<version>`); Task đang resume mà phiên bản không còn thì trả `RECIPE_VERSION_UNAVAILABLE`, không chạy sang phiên bản khác.
- Lô lặp (ví dụ thu thập nhiều mục) nằm trong Collection Ledger.
- Danh mục: `GET /background/recipes`. Ví dụ: thu thập playlist/nhiều nguồn vào Wiki ([Flow 17](../flows/17-batch-source-collection.md)).
- Form trong Studio dựng từ `params_schema`: `string` (thêm `format: uri` cho URL), `integer` có `minimum`/`maximum`, `boolean`, `enum` hoặc `x-options-source` cho lựa chọn động, `array<string>` mỗi dòng một mục. Server vẫn kiểm lại; lỗi có `validation_path` hiện cạnh trường.
- Recipe thu thập video nhận **một** trong hai: URL playlist, hoặc danh sách tối đa 50 URL YouTube. Ô **Ingest vào Wiki sau khi thu thập** mặc định tắt: video vẫn lưu trong `sources/`, nhưng Auto-Flow bỏ qua cho đến khi bạn yêu cầu.
- Trang chi tiết Job hiện từng bước của recipe phía trên timeline. Studio không tạo, sửa hay đặt lịch recipe.

## 6. Skills

Skill là thư mục `skills/<id>/SKILL.md`, là **nguồn sự thật duy nhất** cho cả server và thư viện agent; không có bảng skill trong database ([ADR 0195](../adr/0195-agents-and-job-skills.md)).

### Định dạng

```markdown
---
name: "web-fetch-policy"
description: "Khi nào nạp skill này: mô tả ngắn để agent quyết định tải."
requires_tools: fetch_html, fetch_rendered_html, html_extract_article
---

# Tiêu đề và hướng dẫn
Nội dung Markdown: cổng điều kiện, quy trình, giới hạn cứng, ví dụ.
```

`description` là thứ agent đọc để quyết định có nạp skill hay không, nên ghi rõ **khi nào** dùng. `requires_tools` liệt kê tool skill cần.

### Built-in Job Skills (12)

`batch-source-collection`, `daily-synthesis-staging`, `daily-task-reminder`, `trading-chart`, `web-fetch-policy`, `wiki-chat`, `wiki-ingest`, `wiki-lint`, `wiki-page-format`, `wiki-query`, `wiki-synthesis-filing`, `wiki-taxonomy`. Bản nguồn nằm ở `crates/vela-server/builtin-skills/<id>/SKILL.md` và được nhúng vào binary.

### Vòng đời

- Server **tự hạt giống và tự phục hồi** built-in skill thiếu hoặc hỏng; nội dung bị thay được giữ ở file ẩn cạnh nó.
- Bản trên đĩa chưa sửa thì **tự nâng cấp** theo Skill Base Version khi phát hành; bản Admin đã sửa thì được giữ nguyên. Admin API tách cờ "đã sửa" khỏi "bản mặc định có cập nhật".
- Built-in không xóa được (`builtin_skill_cannot_be_deleted`); custom skill thì xóa được và việc xóa cũng gỡ ID khỏi mọi Sub-Agent đang tham chiếu.
- Skill custom hỏng hiển thị trạng thái `invalid` kèm lý do, không làm server lỗi khởi động.
- Thay đổi áp dụng nóng (`reload_skills`), không restart và không ảnh hưởng Agent Run đang chạy.

### Quản trị

`GET/PUT/DELETE /api/admin/background/skills/{id}` với ETag: `If-None-Match: *` khi tạo, `If-Match` khi sửa/xóa; mọi ghi tuần tự hóa. Trong Studio dùng trang Skills. Tool allowlist và quyền agent: [tool-allowlist](../api/tool-allowlist.md).

### Viết skill mới

1. Tạo `skills/<id>/SKILL.md` (hoặc qua Studio) với `name` trùng thư mục.
2. Viết `description` theo dạng "Load when …".
3. Khai `requires_tools` đúng tên tool; skill lạ trong quyền agent chỉ bị thu hẹp, không gây lỗi.
4. Gán skill cho Sub-Agent cần dùng (Admin Sub-Agent catalog, [ADR 0195](../adr/0195-agents-and-job-skills.md)).
5. Thử bằng một Job nhỏ; kiểm tra sự kiện trong timeline.

## 7. Sub-Agent

Sub-Agent catalog do Admin quản lý (`POST/DELETE /background/agents`).

## 8. Reminders

Reminder của Device chạy qua `ReminderCoordinator` trong `vela.db` (không qua `TaskFeedItem`); xem [notifications-reminders-push](notifications-reminders-push.md).

## 9. Xử lý sự cố

| Triệu chứng | Kiểm tra |
| --- | --- |
| Không tạo được Job | *Agent nền* đã bật chưa, LLM mặc định của server hoặc LLM chọn ở Jobs → Settings |
| Server báo không lấy được khóa sở hữu | Có process khác đang dùng `[orchestrator].store_dir` |
| Job dừng `stopped` | Hết ngân sách; gửi follow-up |
| Tool YouTube/media lỗi | Thiếu `yt-dlp`/`ffmpeg` trong `PATH` |
| Skill không thấy | Skill `invalid` (xem lý do), tên thư mục khác `name` |
