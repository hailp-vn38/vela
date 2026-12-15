# 08: Migration dữ liệu cũ

Status: ready-for-agent

**What to build:** Khi khởi động, dữ liệu cũ chuyển sang mô hình mới. Mỗi dòng `providers`, và mỗi instance trong file config, có adapter `llm_gateway` hoặc adapter `openai` có `gateway_binding`, trở thành một dòng `llm_gateway_models`. Mọi provider ref trỏ tới chúng (key của dòng `providers`, `config:llm:<key>`) được đổi sang `gateway:<model ref>`. Alias và usage của Inference API được đổi sang `model_ref`. Backup chứa `llm_gateway_models`, và nhập backup cũ cũng được chuyển.

Xem spec: [Danh mục model](../spec.md#danh-mục-model-llm_gateway_models-crate-sở-hữu), [Instance gateway trong file config](../spec.md#instance-gateway-trong-file-config), [Backup](../spec.md#backup), [Inference API](../spec.md#inference-api). Invariant G4, G6.

**Blocked by:** 06, 07

## Chi tiết

- Bước đầu, trước khi code: liệt kê **mọi** chỗ lưu provider ref của LLM (agent settings, templates, news, knowledge, background settings, pins, alias, và các chỗ khác tìm được), kèm bảng và cột. Đếm trên DB dev số dòng cần đổi, số dòng có `base_url` khác rỗng, số dòng `account:<key>`. Ghi tất cả vào Comments.
- Ánh xạ: `pool:<vendor>` + `model` → `<mã>/<model>`. `account:<key>` → `<mã>/<model>@<key>`, trong đó vendor lấy từ tài khoản. `pool:muse` → `mu/<model>`.
- Hai dòng provider ra cùng một model ref nhưng cấu hình khác nhau: giữ dòng có `id` nhỏ nhất, log `warn` kèm dòng bị bỏ. Ref tới dòng bị bỏ vẫn đổi sang model ref chung.
- Dòng không có `tags` thì ghi tags hiệu lực vào `tags_json`. Muse mặc định `chat`, `vision`, `image`, `video`.
- Instance trong file config: tạo dòng model nếu chưa có, đổi ref `config:llm:<key>`. Không sửa file config.
- Alias: điền `inference_api_aliases.model_ref` từ `provider_id` (cột do issue 07 thêm).
- Usage: đổi `inference_api_usage_hourly.model_id` từ id dài sang dạng chuẩn. Trùng khoá thì cộng dồn các bộ đếm.
- Dòng provider cũ được tắt (`enabled = 0`), không xoá, để có đường lui. Issue 09 mới xoá.
- `load_bound_providers` chuyển sang liệt kê các ref `gateway:*@<account>` từ đúng các chỗ lưu ref đã liệt kê ở bước đầu. Nguồn do `vela-server` cung cấp qua một trait nhỏ của crate (G3).
- Backup: thêm `llm_gateway_models` vào bundle (codec, inspector, importer `replace` và `upsert`). Sau khi nhập backup thì chạy lại migration này.
- Chạy được nhiều lần (G4): model ref đã có thì bỏ qua, ref đã ở dạng `gateway:` thì không đổi.
- Nên viết bằng Rust lúc startup thay vì SQL thuần, vì cần `ModelRef` và đọc JSON config. Nếu chọn SQL thì ghi lý do vào Comments.

## Acceptance

- [ ] `g4_migration_is_idempotent`: chạy hai lần, lần hai không đổi gì.
- [ ] `g4_bad_row_is_kept_and_logged`: một dòng config hỏng không chặn các dòng khác.
- [ ] Agent trỏ tới dòng `llm_gateway` cũ, sau migration trỏ tới `gateway:<model ref>` và chạy được.
- [ ] Alias cũ của Inference API vẫn gọi đúng model.
- [ ] Agent trỏ tới `config:llm:<key>` của một instance gateway trong file config, sau migration trỏ tới `gateway:<model ref>` và chạy được.
- [ ] Model Muse không có `tags` vẫn có `image` và `video` sau migration.
- [ ] Nhập một backup cũ (còn dòng `llm_gateway`) ra dữ liệu theo mô hình mới. Xuất rồi nhập lại backup mới thì giữ nguyên `llm_gateway_models`.
- [ ] Màn hình tài khoản gateway vẫn liệt kê đúng các ref đang ghim tài khoản.
- [ ] Chạy trên một bản sao DB dev, ghi số dòng đã đổi vào Comments.
- [ ] `scripts/agent-test.sh package vela-server` pass.

## Comments

### Kiểm kê provider ref (bước đầu, trước khi code)

- **DB sống.** `config.toml` (gitignored, gốc repo) đặt `[database] url = "sqlite://data/server/voice-agent.db"`, nên đây là DB server đang dùng. Ticket ghi `vela.db`, nhưng `data/server/vela.db` là DB cũ, dừng ở migration 0150 và không có dòng `providers`. Bản sao làm việc: `/private/tmp/claude-501/s/748590043514/scratchpad/t08/voice-agent.db` (kèm `-wal`, `-shm`). DB đang ở migration 0151, nên 0152–0154 chưa chạy trên đó.
- **DB phụ có ref:** `data/orchestrator-store/orchestrator.db` (`agent_runs.provider_id`), `data/news/news.sqlite` (`settings.llm_provider`), `data/orchestrator-store/agent_settings.json` (file, không phải DB). `wiki.sqlite` không có ref LLM.
- **Nơi lưu provider ref LLM và số dòng trên DB dev:**

| Nơi lưu | Bảng.cột (hoặc file) | Ref | Dòng cần đổi |
| --- | --- | --- | --- |
| providers (llm_gateway, hoặc openai có gateway_binding) | `providers.key`, `config_json` | `llm_<hex>` | 7 dòng: 7 `pool:*`, 0 `account:*`, 0 `base_url` khác rỗng, 0 thiếu `tags` |
| Cài đặt nền | `background_settings.orchestrator_llm_provider`, `worker_llm_provider` | `config:llm:openai_primary` | 0 (instance openai không có gateway_binding) |
| Knowledge | `knowledge_processing_settings.analysis_provider_ref` | NULL | 0 |
| Template | `template_provider_bindings` (source `database`, `provider_id`) | `providers.id` | 2 dòng (id 25, 26, trỏ tới provider 12) |
| Alias Inference API | `inference_api_aliases.provider_id` | `providers.id` | 1 dòng (alias `new` → provider 16) |
| Usage Inference API | `inference_api_usage_hourly.model_id` | id dài | 5 dòng, 2 model_id dài: `github_copilot/gpt-4o-mini` (1), `openai_codex/gpt-6-luna` (4) |
| Usage LLM | `llm_usage_hourly.provider_key` | `llm_<hex>` | 58 dòng thuộc 7 key cần đổi. 13 dòng thuộc key không migrate (`llm_6306…`, `llm_aadf…`) |
| Lịch sử job | `job_agent_sessions.provider_route_json` | JSON | 0 dòng |
| Agent settings (file) | `data/orchestrator-store/agent_settings.json`: `orchestrator_llm_provider`, `worker_llm_provider`, `wiki_chat_llm_provider`, `agents.*.provider_ref`, `agents.*.tool_providers.*` | `llm_<hex>` | 5 ref cần đổi (`llm_55bf…` ×3, `llm_ed659…` ×1, `llm_348f…` ×1) |
| Agent settings, ref treo | cùng file: `agents.agent_search.provider_ref`, `agents.media_creator.tool_providers.{image_create,video_create}` | `llm_8e7e…` | 3 ref trỏ tới key không có dòng `providers` trên DB dev |
| Lịch sử run | `orchestrator.db` `agent_runs.provider_id` | `llm_55bf…` | 2 dòng |
| Tin tức | `news.sqlite` `settings.llm_provider` | `llm_ed659…` | 1 dòng |
| Tài khoản | `llm_gateway_accounts` | không có ref | 4 tài khoản (github_copilot, gemini, openai_codex, muse), dùng để suy ra vendor của `account:<key>` |
| ASR/TTS pins | `job_asr_provider_pins`, `job_tts_provider_pins` | chỉ ASR/TTS | không tính (không phải LLM) |

- **Số dòng model dự kiến:** 7 dòng `providers` → 6 dòng `llm_gateway_models` (`mu/muse-all` trùng giữa id 20 và 21). Kết quả mong đợi: `gh/gpt-4o-mini`, `gm/gemini-3.8-flash-tiered`, `cx/gpt-5.6-luna`, `cx/gpt-6-luna`, `mu/muse-all`, `gm/gemini-4-hydrogen-medium`.
- **Instance trong file config:** `config.toml` có 1 instance LLM, `openai_primary` (adapter `openai`, không có `gateway_binding`). Đây không phải instance gateway nên không tạo model và ref giữ nguyên. Test dùng cấu hình riêng để kiểm đường instance.

### Quyết định và điểm lệch khỏi ticket (ghi trước khi code)

- **D1 Phạm vi ref.** Ngoài các chỗ ticket liệt kê, đổi thêm `llm_usage_hourly.provider_key` (58 dòng, gộp trùng khoá bằng cách cộng bộ đếm, `provider_id` đặt NULL vì model gateway không có dòng `providers`) và `agent_runs.provider_id` trong `orchestrator.db`. Lý do: cả hai đều là provider ref LLM, và G6 không cho phép ref cũ còn sót lại ở đường đọc.
- **D2 ASR/TTS pins** không đổi, vì không chứa ref LLM.
- **D3 Ref treo** (`llm_8e7e…`, 3 chỗ trong agent settings) không có dòng để chuyển. Giữ nguyên và log `warn`, không xoá.
- **D4 Dòng trùng model ref.** Với `mu/muse-all`, giữ dòng `providers.id` nhỏ nhất (20) và log `warn` cho id 21. Dòng 21 có `account_concurrency=4`, `reasoning_effort=high`, `cdp_port`, `headless` bị bỏ. Ref tới 21 vẫn đổi sang `mu/muse-all`.
- **D5 base_url.** Dòng có `base_url` khác rỗng: bỏ giá trị, log `warn` (spec). DB dev có 0 dòng như vậy.
- **D6 timeout.** Bảng mới không có `timeout_ms`. Migration chỉ ghi `max_total_ms` khi `timeout_ms` cũ làm `max_total` cao hơn mặc định (đúng với `resolve()`), nên dữ liệu dev không ghi giá trị timeout nào.
- **D7 tags.** Lấy bằng `llm_config_tags` (cùng luật đang chạy), nên Muse không có `tags` nhận `chat, vision, image, video`. DB dev không có dòng nào thiếu tags.
- **D8 Pin tài khoản.** `load_bound_providers` chỉ liệt kê `gateway:*@<account>` (spec). Các mục theo `pool:<vendor>` mà màn hình tài khoản hiện hiển thị sẽ biến mất, vì một ref pool không ghim tài khoản. DB dev có 0 binding `account:` nên mất 7 mục pool. Đây là thay đổi hành vi, cần xác nhận.
- **D9 Backup.** `BUNDLE_SCHEMA_VERSION` giữ nguyên là 1. Trường `llm_gateway_models` có `serde(default)`, nên bundle cũ vẫn đọc được.
- **D10 Startup.** Migration chạy ngay sau `Database::connect`, và lại sau khi nhập backup (sau khi ghi companion `agent_settings.json`, dùng `report.ref_map` để sửa JSON của backup trước khi lưu).
- **D11 Kiểm tra trên DB dev.** Bản sao `voice-agent.db` ở migration 0151. Startup sẽ chạy 0152–0154 rồi migration của ticket này. Số dòng thực tế sẽ ghi sau khi chạy.
