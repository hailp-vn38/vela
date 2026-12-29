# Mở rộng hệ thống

Công thức cho các thay đổi thường gặp. Mỗi mục trỏ tới nơi trong mã và ADR cần đọc trước. Quy trình chung (test qua `scripts/agent-test.sh`, thay đổi nhỏ, ADR cho quyết định mới): [README.md](README.md). Đường dẫn dưới đây tính từ `crates/vela-server/src/` nếu không ghi khác.

> Các bước được rút ra từ cấu trúc mã và ADR; hãy đọc một ví dụ gần nhất trong mã trước khi làm và để test phát hiện phần thiếu.

## 1. Thêm Provider Adapter

Đọc [ADR 0183](../adr/0183-provider-adapters-models-and-benchmark.md).

1. Tạo thư mục adapter dưới `providers/<kind>/<tên>/` (kind: `asr`, `llm`, `tts`, `vad`), cài trait của loại đó (`providers/<kind>/traits.rs`).
2. Thêm **một** `ProviderAdapterRegistration` vào `REGISTRATIONS` trong `providers/registry.rs`: nó cung cấp descriptor, factory, kiểm tra cấu hình/credential, health probe (`HealthProbe::Remote|LocalRuntime|LlmGatewayPool|None`) và, nếu chạy model trên host, local runtime registration cùng Provider Asset Manager. Adapter remote không có kế hoạch chuẩn bị model cục bộ.
3. Thêm biến thể vào enum cấu hình typed tương ứng (cấu hình của provider trên web, và `[providers.<kind>.instances.<id>]` của file config benchmark); cấu hình không chứa credential ([ADR 0183](../adr/0183-provider-adapters-models-and-benchmark.md)).
4. TTS: khai báo quy tắc binding, voice catalog và diagnostic trong thư mục adapter (`tts/rules.rs`, `voice_catalog.rs`).
5. Với adapter local, khai báo `default_peak_bytes_per_replica` trong `LocalAdapterRegistration` (đo bằng `provider-runtime-bench`, ghi số đo vào comment) và số luồng mặc định ở `[runtime.onnx.threads]` nếu dùng ONNX. Adapter không có `local` dùng mặc định 64 MiB. Bảng `[provider_runtime.estimated_peak_bytes]` chỉ là override tùy chọn của người vận hành.
6. Test registry (kiểm các phần bắt buộc theo loại) và qualification ([ADR 0183](../adr/0183-provider-adapters-models-and-benchmark.md)); benchmark bằng `provider-bench`.
7. Cập nhật `config.example.toml`, [configuration.md](../reference/configuration.md) và [providers.md](../guides/providers.md).

Thêm/bỏ adapter cần build lại và restart; không có plugin lúc chạy.

## 2. Thêm tool cho agent giọng nói (builtin)

1. Định nghĩa `ToolDefinition` (tên, mô tả, JSON schema `additionalProperties: false`) trong `tools/builtin.rs` kèm hằng tên và hàm `is_*_tool_name`.
2. Nối vào catalog của phiên (`tools/catalog/`, [ADR 0187](../adr/0187-tools-and-mcp.md)) và bộ thực thi: kết quả theo một hình dạng `ToolResult`, có giới hạn thời gian và đồng thời ([ADR 0187](../adr/0187-tools-and-mcp.md)).
3. Cổng quyền: cờ theo Agent/Device nếu cần (ví dụ `memory_mode`, `reminders_enabled`); tool không được lộ khi cổng tắt.
4. Kết quả tool là dữ liệu không đáng tin, nêu rõ trong mô tả; không để kết quả lộ bí mật. Cắt theo độ dài tối đa của kết quả tool trong Cài đặt hệ thống.
5. Test trong `tests/builtin_tools.rs` hoặc test cạnh module; thêm vào [tool-allowlist](../api/tool-allowlist.md) nếu bề mặt Admin đổi.

## 3. Thêm công cụ cho agent nền (Task)

Công cụ của agent nền nằm ở `WorkspaceToolKit`/HostTool trong `services/task_flow/` (xem [Flow 16](../flows/16-task-flow-multi-kind-artifacts.md)). Tool xuất bản artifact qua ArtifactStore, không tự đọc đường dẫn. Khai báo tool mà skill cần ở `requires_tools` ([ADR 0195](../adr/0195-agents-and-job-skills.md)) và gán quyền cho Sub-Agent trong catalog.

## 4. Thêm Skill

Tạo `skills/<id>/SKILL.md` (frontmatter `name`, `description`, `requires_tools`). Built-in skill nằm ở `crates/vela-server/builtin-skills/<id>/SKILL.md` và được nhúng vào binary; sửa built-in cần thêm vào danh sách nhúng và cân nhắc Skill Base Version ([ADR 0195](../adr/0195-agents-and-job-skills.md)). Xem [jobs-and-skills](../guides/jobs-and-skills.md#6-skills).

## 5. Thêm Task Recipe

Recipe được **định nghĩa trong Rust**, không do LLM hay Admin sinh ([ADR 0194](../adr/0194-background-tasks-orchestrator.md)): `id`, `version`, `params_schema`, `outline`, `max_steps`, hàm thuần `next`/`progress` trên tham số và transcript. Tăng `version` khi đổi hành vi (Task đang resume được ghim phiên bản). Đăng ký trong registry recipe của `services/task_flow/`; UI tự dựng form từ `params_schema` ([task-recipe-ui](../guides/jobs-and-skills.md)).

## 6. Thêm Crawl Flow dựng sẵn

Thêm `crates/vela-server/builtin-crawl-flows/<id>.toml` và liệt kê file trong danh sách `include_str!` nạp flow dựng sẵn; flow lỗi validate làm server không khởi động và có test bắt. Flow dựng sẵn mặc định `enabled = false`. Quy tắc validate: [web-crawl](../guides/web-crawl.md#quy-tắc). Cần kiểu xác thực mới thì viết strategy Rust có test, không mở rộng DSL.

## 7. Thêm route Admin API

1. Handler trong `app/admin/<nhóm>/` dùng `error(&request, status, "code_chuỗi")`; mutation dùng `If-Match`/revision (CAS, [ADR 0193](../adr/0193-admin-api-auth-and-system-settings.md)) và ghi `admin_audit_events` trong cùng transaction. Thay đổi quyền phải thu hồi phiên đang giữ snapshot qua `security(&state)` ([ADR 0184](../adr/0184-provider-runtime-memory-and-health.md)).
2. Đăng ký vào `app/admin/router.rs` (nhóm route phù hợp, đi qua lớp `authenticate`). Route công khai duy nhất là nhóm `auth`.
3. Truy vấn SQL chỉ trong `database/` (kiểm bằng `check-sqlx-placement.py`).
4. Test trong `tests/admin_api/` (và tham chiếu thêm trong Postman collection). Với service đặt trong slot riêng tư của `AppState`, test router đồng vị trí có thể dùng fake dependency; test phải đi qua HTTP router và kiểm tra xác thực. News dùng ngoại lệ này để tiêm `FakePages`/`FakeLlm`.
5. Cập nhật [admin-api.md](../reference/admin-api.md) và API client của Studio (`apps/admin-web/src/api/`).

## 8. Thêm migration và bảng

1. Tạo `crates/vela-server/migrations/NNNN_tên.sql` với số kế tiếp (hiện cao nhất `0149`). Forward-only, không viết down ([ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)).
2. Bảng chứa credential dùng ciphertext với AAD theo khóa tự nhiên ([ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)).
3. Thêm truy cập vào `database/<miền>/`; nếu bảng thuộc control plane cần backup, cập nhật codec/bundle (`database/backup/`, [ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)).
4. Ghi vào [database-schema.md](../reference/database-schema.md). Thử trên database có dữ liệu thật trước khi phát hành vì không thể hạ cấp schema.

## 9. Thêm khóa cấu hình

1. Thêm field (có `#[serde(default)]` hoặc mặc định hợp lý) vào cấu trúc trong `config/mod.rs`, mặc định ở `config/defaults.rs`.
2. Kiểm tra ràng buộc trong `config/validation.rs` (giá trị ngoài khoảng, khóa trùng bí mật phải làm startup thất bại); parser nghiêm ngặt từ chối khóa lạ.
3. Nếu có biến môi trường ghi đè, xử lý trong `validation.rs` và nêu ở [configuration.md](../reference/configuration.md).
4. Cập nhật `config.example.toml`, `docker/config.prod.example.toml` nếu liên quan, và test (`config/validation_tests.rs`).

## 10. Thêm message WebSocket

Chỉ khi thật cần: thêm kiểu vào `protocol/client.rs` hoặc `protocol/downlink.rs` (field khai báo theo thứ tự chữ cái để byte trên dây ổn định, có test), xử lý trong actor qua state matrix ([ADR 0180](../adr/0180-voice-protocol-and-session.md)); message mới phải tuân [ADR 0180](../adr/0180-voice-protocol-and-session.md): lỗi sau handshake bị bỏ qua chứ không đóng phiên. Cờ năng lực qua `features` trong `hello`. Cập nhật [đặc tả](../reference/websocket-protocol-v1.md) và firmware tham chiếu.

## 11. Thêm trang Studio

Page ở `apps/admin-web/src/pages/<nhóm>/`, route trong `src/router/index.ts`, API module trong `src/api/`, store Pinia nếu có trạng thái chia sẻ. Dùng cache/revision theo [architecture](../../apps/admin-web/docs/architecture.md); test bằng Vitest (`scripts/agent-test.sh web test`) và Playwright cho luồng chính. Cập nhật [studio.md](../guides/studio.md).

## 12. Thêm ADR và tài liệu

- ADR: sửa thẳng file của chủ đề liên quan trong `docs/adr/`; chủ đề mới thì thêm `NNNN-tên.md`. Quy tắc và số kế tiếp ở [adr/README.md](../adr/README.md).
- Đổi hành vi runtime: cập nhật flow ([flows/](../flows/README.md)), API doc và guide tương ứng trong cùng PR; thêm dòng vào [CHANGELOG](../../CHANGELOG.md).
