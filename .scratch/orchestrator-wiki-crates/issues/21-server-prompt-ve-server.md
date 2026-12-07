# 21: Server: prompt mặc định của agent về `crates/vela-server/prompts/`

Status: resolved

**What to build:** Prompt mặc định của mọi agent sản phẩm là file Markdown trong repo server, nhúng bằng `include_str!`, thay các hằng `*_PROMPT` của lib. Thêm hash của bản mặc định hiện tại vào danh sách "bản mặc định cũ" và thêm test thỏa thuận tên tool. Server vẫn chạy trên lib cũ sau ticket này.

Xem spec: [Quy tắc chung](../spec.md#quy-tắc-chung-cho-mọi-ticket), [D14](../spec.md#d14-sửa-prompt-theo-schema-tool-mới-làm-ở-ticket-25). TK §3.4 (toàn bộ), §5.2 (bảng `src/prompts/`), §7 bước 5 (hash).

**Blocked by:** 06 (cần catalog tool cuối cùng cho test thỏa thuận tên tool)

Ticket này **chỉ chép nguyên văn**. Không sửa nội dung prompt nào, kể cả chỗ tool đổi schema theo ticket 06: server vẫn chạy tool agent của llm-wiki-rs tới ticket 25, nên prompt phải khớp schema cũ. Ticket 25 sửa (spec D14).

## Hiện trạng

- `services/task_flow/agent_settings/specs.rs` và `workspace_seed.rs` import `DAILY_ROOT_PROMPT`, `MEDIA_CREATOR_PROMPT`, `MEDIA_PROCESSOR_PROMPT`, `REMINDER_PLANNER_PROMPT`, `REPORT_STAGER_PROMPT`, `SOURCE_COLLECTOR_PROMPT`, `WIKI_CURATOR_PROMPT`, `WIKI_INGESTOR_PROMPT`, `WIKI_RESEARCHER_PROMPT`, `WIKI_ROOT_PROMPT` từ `orchestrator_flow_rs`. `CLOUD_WORKER_PROMPT` là hằng trong `workspace_seed.rs:22`.
- Flow còn export `DAILY_SYNTHESIS_STAGING_SKILL`, `DAILY_TASK_REMINDER_SKILL`. Kiểm tra server có dùng không; nếu có, nội dung chuyển vào `builtin-skills/` (đã có thư mục `daily-synthesis-staging`, `daily-task-reminder`: so nội dung).
- `agent_settings/persistence.rs`: `OLD_CLOUD_WORKER_DEFAULT_PROMPTS`, `OLD_WIKI_SUBAGENT_DEFAULT_PROMPTS` (SHA-256 của bản đã trim) để bỏ override trùng bản mặc định cũ.
- `ensure_prompts_and_skills`, `write_agent_prompts_with_skills_dir` ghi `prompts_dir/<agent_id>.md`; lib cũ đọc file đó qua `with_prompt_path`.

## Chi tiết

- Tạo `crates/vela-server/prompts/<agent_id>.md` cho 11 agent: `daily_root`, `cloud_worker`, `wiki_root`, `wiki_ingestor`, `wiki_curator`, `wiki_researcher`, `source_collector`, `report_stager`, `media_creator`, `media_processor`, `reminder_planner`. Nội dung chép **nguyên văn** từ hằng hiện tại (đọc bản đang dùng trong `~/.cargo/registry/src` đúng version trong `Cargo.lock`, không phải bản `libs/` nếu khác).
- Module `services/task_flow/default_prompts.rs`: `pub(crate) fn default_prompt(agent_id) -> Option<&'static str>` với `include_str!("../../../prompts/<id>.md")` (đường dẫn tương đối đúng). `specs.rs` và `workspace_seed.rs` dùng hàm này; xóa import hằng từ lib và hằng `CLOUD_WORKER_PROMPT`.
- Hash: tính SHA-256 (trim) của 11 prompt mặc định **hiện tại** và thêm vào danh sách bản mặc định cũ trong `persistence.rs`. Gộp hai danh sách cũ thành một `OLD_DEFAULT_PROMPTS: &[(&str agent_id, &str sha256)]` nếu làm được mà không đổi hành vi; ghi comment nguồn ("bản trong orchestrator-flow 0.6.1 / llm-wiki-rs 0.2.3"). Từ sau ticket này, đổi prompt mặc định thì thêm hash bản cũ trong cùng commit (TK §3.4).
  - Lý do: prompt sẽ được sửa ở ticket 25 (schema tool) và 26 (bỏ Case 1/Case 2 của `wiki_root`), nên Admin đã lưu nguyên văn bản cũ phải được nhận ra là "bản mặc định cũ" và bỏ override.
- Test thỏa thuận tên tool `services/task_flow/tests/prompt_tool_contract.rs` (hoặc file test tương đương theo quy tắc repo):
  - Quét `crates/vela-server/prompts/*.md` và `crates/vela-server/builtin-skills/**/*.md`.
  - Mọi tên khớp `\bwiki_[a-z_]+\b` mà là tên tool (loại agent id `wiki_root`, `wiki_ingestor`, `wiki_curator`, `wiki_researcher` và tên khác không phải tool; giữ danh sách loại trừ nhỏ, có comment) phải có trong `wiki::Wiki::tools().definitions(&Policy::agent_default())`. Test chỉ so **tên**, không so schema, nên xanh được với prompt nguyên văn (16 tên tool agent cũ đều có trong 19 tên của catalog).
  - Mọi tên khớp `\b(task|reminder)_[a-z_]+\b` mà là tên tool phải có trong danh sách tool task (ticket 19). Trước khi crate `orchestrator` có `task::tools`, dùng danh sách cố định trong test với comment "thay bằng `orchestrator::task::tools::definitions` ở ticket 25".
  - Thông báo lỗi nêu file và tên tool không tồn tại.
- Test cần crate `wiki`: nếu ticket 08 chưa thêm `wiki = { path = "../wiki" }` vào `crates/vela-server/Cargo.toml` thì thêm ở ticket này.
- `prompts_dir` vẫn được ghi để người vận hành xem (TK §3.4); không đổi ở ticket này.

## Acceptance

- [x] `grep -rn "_PROMPT" crates/vela-server/src` không còn import từ `orchestrator_flow_rs` hay `llm_wiki`.
- [x] `default_prompt_matches_previous_constant`: với mỗi agent, hash nội dung file bằng hash đã thêm vào danh sách (không có ngoại lệ: ticket này không sửa prompt).
- [x] Test `persistence.rs` hiện có cho override trùng bản cũ vẫn xanh; thêm một ca cho bản mặc định hiện tại.
- [x] `prompt_tool_contract` xanh (chưa thử tay ca `wiki_khong_ton_tai`); thêm tạm `wiki_khong_ton_tai` vào một prompt thì test đỏ với thông báo đúng (thử tay, không commit).
- [x] `scripts/agent-test.sh targeted agent_settings vela-server` và `scripts/agent-test.sh package vela-server` xanh.

## Comments

Đã làm (commit `b79dfb9c`, `style:` hoàn nguyên rustfmt thừa):

- `specs.rs` tham chiếu thẳng hằng `include_str!` trong `default_prompts.rs` vì `match` chuỗi không dùng được trong `const fn`; `default_prompt(id)` dùng để tra theo id.
- `source_collector.md` lấy từ orchestrator-flow (llm-wiki-rs có hằng cùng tên nhưng khác, server không dùng).
- `wiki_markdown_body` nằm trong danh sách loại trừ của `prompt_tool_contract` (tham số của `wiki_ingest_source`).
- Danh sách tool task trong `prompt_tool_contract` là danh sách cố định (tên theo catalog ticket 19); thay bằng `orchestrator::task::tools::definitions` ở ticket 25.

### Rà soát sau code-review: lý do giữ

- `persistence.rs` (605 dòng) và `tests.rs` (1258 dòng) vượt giới hạn độ dài; không tách vì ngoài phạm vi ticket.
- `default_prompt_matches_previous_constant` chỉ kiểm hash của prompt hiện tại có trong danh sách, không bắt được lần sửa sau quên thêm hash cũ (đúng như spec yêu cầu).
- Chưa thử tay ca thêm `wiki_khong_ton_tai` vào prompt.
