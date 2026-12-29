# 09: Gỡ adapter `llm_gateway` cũ và cập nhật tài liệu

Status: resolved

**What to build:** Bỏ adapter `llm_gateway` khỏi registry, bỏ `gateway_binding` ở mọi nơi trong `vela-server`, xoá các dòng provider cũ đã tắt ở issue 08, và cập nhật tài liệu.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu), [Tài liệu cần sửa](../spec.md#tài-liệu-cần-sửa). Invariant G6.

**Blocked by:** 07, 08

## Chi tiết

- Xoá: `providers/llm/gateway/{config.rs, descriptor.rs}`, `provider/{mod.rs, late_bound.rs}` (phần HTTP), `LlmGatewayConfig`, `delegates_credentials_to_gateway`, trường `gateway_binding` trong `OpenAiConfig`, `ResolvedLlmProvider.gateway_binding`, `llm_config_tags` phần Muse.
- Phần còn lại của `providers/llm/gateway` chỉ là Muse. Đổi tên module thành `providers/llm/muse`.
- Bỏ `pub use` chuyển tiếp ở `services::llm_gateway`. Sửa đường dẫn `use` sang `llm_gateway::…`.
- Một migration, theo đúng thứ tự: dựng lại `inference_api_aliases` (bỏ `provider_id` và FK `ON DELETE CASCADE`, đặt `model_ref NOT NULL`), rồi mới xoá các dòng provider đã tắt ở issue 08.
- Parse file config gặp adapter `llm_gateway` hoặc trường `gateway_binding` thì dừng khởi động, với lỗi nêu tên instance và bảo dùng model trong `llm_gateway_models`.
- Tài liệu: ADR mới; `.scratch/llm-gateway-crate/build-split-assessment.md` (mục 6, mục 7, "Cách đo lại"); `GLOSSARY.md`; `AGENTS.md` mục "Library crates".
- Đo lại thời gian build, ghi vào tài liệu đánh giá.

## Acceptance

- [x] `rg "gateway_binding|LlmGatewayConfig|ADAPTER_NAME: &str = \"llm_gateway\"" crates/vela-server/src` không còn kết quả (trừ migration).
- [x] Alias của Inference API còn nguyên sau khi xoá dòng provider cũ.
- [x] File config còn instance `llm_gateway` thì khởi động báo lỗi nêu tên instance.
- [x] `scripts/agent-test.sh full` và `web test` pass.
- [x] Số đo build mới có trong tài liệu đánh giá.

## Comments


### Thứ tự migration (quyết định, ghi trước khi viết SQL)

- **Thứ tự thật khi khởi động:** `Database::connect` chạy sqlx (`0001`–`0154`) rồi mới tới `migrate_llm_gateway` (`app/startup.rs`). Nên một migration SQL mới luôn chạy **trước** khi ticket 08 điền `model_ref` cho alias.
- **Hệ quả đã kiểm chứng:** `0154` để `model_ref` NULL với mọi alias cũ. Một bảng dựng lại bằng SQL với `model_ref NOT NULL` sẽ lỗi `NOT NULL` trên DB đã nâng cấp, hoặc làm mất alias nếu lọc bỏ. Vì vậy bước (a) và (b) chạy **trong Rust**, trong `migrate()`, sau mọi bước chuyển ref, trong một transaction (`database/llm_gateway_migration/retire.rs`). Không có file `0155`. Đây là lệch khỏi chữ của ticket ("một migration SQL").
- **Bước (a) dựng lại:** `inference_api_aliases` được dựng lại không có `provider_id` và không có FK, với `model_ref TEXT NOT NULL UNIQUE REFERENCES llm_gateway_models(model_ref) ON DELETE CASCADE ON UPDATE CASCADE`.
- **Bước (b) xóa:** chỉ xóa `providers` mà chính lần chạy này đã chuyển (theo `ref_map`). Dòng không chuyển được (skipped) giữ nguyên, đúng G4.
- **Chờ alias chưa có model (quyết định D21):** khi còn alias có `model_ref IS NULL` (ví dụ alias trỏ tới dòng bị skipped, hoặc D14), **cả bước (a) lẫn (b) đều chờ**: không dựng lại, không xóa, cảnh báo ghi log mỗi lần khởi động. Lý do: giữ được mọi alias (acceptance "alias còn nguyên"), vì `model_ref NOT NULL` không thể giữ alias chưa ánh xạ. Hệ quả: schema cũ còn tới khi người vận hành xử lý alias đó.
- **Xóa có chịu lỗi RESTRICT (quyết định D22):** mỗi dòng xóa riêng; nếu một bảng còn tham chiếu RESTRICT (`template_provider_bindings`, `speaker_*`), dòng đó được giữ và log, không làm hỏng khởi động. Lỗi nhận diện bằng thông điệp `FOREIGN KEY constraint failed`, vì SQLite trả mã mở rộng 1811 trên build này chứ không phải 787.
- **Chạy lại (G4):** lần chạy sau khi đã xóa không đổi gì (`changes=0`, `created=0`), đã kiểm trong test và trên DB bản sao.

### Chứng minh trên bản sao DB dev (chạy đường khởi động thật)

Bản sao: `/private/tmp/claude-501/s/748590043514/scratchpad/t09/proof/voice-agent.db`, lấy từ snapshot ticket 08 (`_sqlx_migrations` max = 151, 7 dòng `llm_gateway` bật, 1 alias `new` → provider 16). Chạy `Database::connect` (sqlx 0152–0154) rồi `migrate()`, như khởi động.

- Trước: alias `[("new", provider_id=16, model_ref=NULL)]`, 10 dòng `llm`/`openai`/`llm_gateway` (7 gateway + 3 openai không binding).
- Lần 1: `created=6`, `existing=0`, `changes=150`, `skipped=[]`, `duplicates=[llm_0f7a…]`.
- Alias sau: `new → gm/gemini-3.8-flash-tiered`; `InferenceApi::resolve("new")` trả đúng model; cột alias còn `alias, model_ref, created_at`.
- Model sau: `cx/gpt-5.6-luna, cx/gpt-6-luna, gh/gpt-4o-mini, gm/gemini-3.8-flash-tiered, gm/gemini-4-hydrogen-medium, mu/muse-all` (6 dòng, đúng danh sách ticket 08).
- Dòng `llm` còn lại: 3 dòng `openai` không binding (`llm_6306…`, `llm_e4cd…`, `llm_aadf…`), không thuộc phạm vi chuyển.
- Lần 2: `changes=0`, `created=0`.

Bản sao được tạo từ snapshot mỗi lần chạy, không mở `data/`. Bài kiểm này là tạm thời, không commit.

### Các quyết định khác

- **Config (D23):** startup từ chối instance `llm` mang hình dạng cũ (adapter `llm_gateway`, hoặc `gateway_binding`) và nêu tên instance. Logic nhận diện nằm trong `database/llm_gateway_migration/legacy_config.rs`, vì mô-đun này giữ mọi tên cũ (rg acceptance "trừ migration"). `config/validation.rs` chỉ gọi nó, theo mẫu `reject_removed_admin_key`. Nguồn instance của migration bị bỏ, vì instance cũ không còn đến được đó.
- **Bản đóng băng (D24):** `legacy_row.rs` giữ hình dạng cũ của dòng `llm_gateway` và `openai` có binding; migration không còn import kiểu đã xóa. Hàm nhận diện tag Muse cũ nằm trong migration, không phụ thuộc `llm_config_tags`.
- **Đổi tên kiểu (D25):** `LlmGatewayConfig` → `GatewayModelConfig` (`providers/gateway_model_config.rs`), trường `gateway_binding` → `binding`. Bỏ `cdp_port`, `headless` (không ai đọc), `endpoint_for`, `normalize_endpoint*`. Giữ `base_url` làm seam của test G1.
- **Timeout dùng chung (D26):** `TimeoutProfile`, `CustomLimits`, `resolve`, `valid_timeout_bounds` chuyển sang `providers/llm/timeout.rs`, vì adapter `openai` vẫn dùng.
- **Provider `gateway:` (D27):** `GatewayLlmProvider` chuyển sang `providers/gateway_llm.rs`; Muse ở `providers/llm/muse/` (đổi tên từ `providers/llm/gateway/`), gồm `provider/` (`MuseProvider`, `muse_ops`, `muse_task`). Trait `AgentTaskProvider`/`DurableMediaProvider` còn ở `vela-server`, nên Muse chưa vào crate (đúng "không thuộc mục tiêu").
- **Route agent (D28):** `ResolvedLlmProvider.gateway_binding` bỏ; route trực tiếp giữ phần tử thứ tư là `null` trong identity để fingerprint không đổi.
- **Test chuyển/xóa:** `gateway/tests.rs` và `facade_tests.rs` xóa. Giữ và chuyển: test G1 (đổi thành đường `gateway:`, khẳng định giá trị theo row), test clamp generation override, test khóa vendor tài khoản (`providers/gateway_llm_tests.rs`); test quota Muse (`muse/provider/provider_tests.rs`); test usage/lease của route agent (`model_gateway/tests/runtime.rs`, đổi thành model row `gh/gpt-test`). Xóa: test descriptor, openai-với-binding, late-bound, diagnostic của adapter, busy-rejection của adapter, test factory chọn Muse qua binding, test endpoint normalization, test catalog qua `llm_gateway` (đã có tương đương trong `gateway_models_tests.rs`), test G1 so với đường HTTP cũ (đổi thành giá trị literal).
- **Pin tài khoản (admin):** test `admin_llm_gateway_routes_and_provider_binding_lifecycle` giữ invariant 409 khi xóa tài khoản đang ghim, nhưng ghim bằng `background_settings.worker_llm_provider = gateway:cx/…@<account>` thay cho provider có binding.
- **Admin web còn code chết (ngoài phạm vi ticket):** `ProviderFormModal.vue`, `ProviderCreatePage.vue`, `ProviderDetailPage.vue` còn `supportsGatewayBinding` (luôn `false`) và các nhánh `llm_gateway`/`gateway_binding`, cùng test `ProviderFormModal.test.ts`. Ticket 07 ghi là xóa ở ticket 09, nhưng phạm vi ticket này là `vela-server`. Để làm như follow-up riêng.
- **Hành vi đổi (cần người xem):** (1) dòng cũ không chuyển được giờ không gọi được; (2) dòng `openai` còn bật có `gateway_binding` (dòng migration bỏ qua) không còn hợp lệ với schema `openai` nên không nạp được; (3) `llm_config_tags` bỏ heuristic Muse, nên dòng `openai` có tên model `muse-…` không còn tag Muse mặc định.

### Kết quả kiểm tra và số đo

- `rg "gateway_binding|LlmGatewayConfig|ADAPTER_NAME: &str = \"llm_gateway\"" crates/vela-server/src`: chỉ còn kết quả trong `database/llm_gateway_migration/` (được miễn theo acceptance). Ngoài mô-đun migration: 0 kết quả.
- `scripts/agent-test.sh targeted llm_gateway_migration vela-server`: PASS (gồm `aliases_are_rebuilt…`, `while_an_alias_is_unmapped…`, `a_run_after_the_delete…`, `a_row_a_restricting_reference…`, `an_alias_can_be_set_after_the_rebuild…`, `old_backup_with_legacy…`, và test config `a_gateway_binding…`).
- `targeted gateway vela-server`: PASS (gồm G1/clamp/khóa vendor của `gateway:`, quota Muse, pin tài khoản 409, nhánh agent của route).
- `scripts/agent-test.sh check vela-server`: PASS.
- `scripts/agent-test.sh package vela-server`: lần đầu FAIL ở `provider_registry` (assert cũ `llm_gateway` còn được đăng ký; đã đổi thành adapter không còn). Chạy lại: PASS (681 s).
- `scripts/agent-test.sh full`: lần đầu FAIL do ổ đĩa đầy (`No space left on device` khi link, không phải lỗi test). Chạy `scripts/agent-test.sh prune` (giải phóng 98 GiB), rồi chạy lại: PASS (833 s).
- `scripts/agent-test.sh web test`: PASS (48 s).
- Số đo build trên cây cuối, profile `dev`, theo mục "Cách đo lại" (file đo: `crates/vela-server/src/config/validation.rs`):
  - `touch config/validation.rs` + `cargo check -p vela-server`: 10,31 s; `cargo build -p vela-server`: 17,62 s.
  - `touch crates/llm-gateway/src/wire/openai.rs` + `cargo check -p vela-server`: 10,37 s; `cargo build -p vela-server`: 14,65 s.
  - Số đã ghi vào `.scratch/llm-gateway-crate/build-split-assessment.md`, mục 1 "Đo lại sau khi gỡ adapter".

### Phạm vi và ghi chú

- Commit trên nhánh `feat/llm-gateway-ticket-09`: đổi cấu hình (`config guard`), migration + alias writer, đổi import sang crate `llm_gateway` (không đổi hành vi), gỡ adapter + đổi tên `muse`, tài liệu (ADR 0169, glossary, AGENTS.md, chỉ mục ADR), và cập nhật tài liệu đánh giá.
- Admin web còn code chết (`supportsGatewayBinding` luôn `false`, các nhánh `llm_gateway`/`gateway_binding` trong `ProviderFormModal.vue`, `ProviderCreatePage.vue`, `ProviderDetailPage.vue` và test). Ticket 07 ghi là xóa ở ticket này, nhưng acceptance và phạm vi ticket là `vela-server`; để làm như follow-up riêng, không đổi hành vi UI ở ticket này.
- Nhánh `feat/llm-gateway-crate` chưa tiến thêm kể từ `f99b6ffb`, nên bước merge là no-op.

### Review llm-gateway-crate (đợt sửa lỗi review)

- **UI adapter cũ đã gỡ** trong `ProviderCreatePage.vue` (nhánh `llm_gateway` ở chọn base URL và mặc định adapter, bộ lọc danh sách adapter) và `ProviderDetailPage.vue` (`hasGatewayBinding`, chỉ còn `payload.apiKey`). Không có thay đổi hành vi với provider hợp lệ, vì server không còn trả adapter `llm_gateway`.
- **Key i18n.** `llmGateway.poolPage.conceptDesc` còn được `LlmGatewayPoolDetailPage.vue` dùng, nên giữ key và chỉ đổi nội dung (en và vi) để không còn nhắc `gateway_binding`.
- **Còn lại (theo dõi sau, chưa làm trong đợt này):** `ProviderCreatePage.vue` còn khối `supportsGatewayBinding` (luôn `false`), `updateGatewayBinding` và các trường `gateway_binding` trong template; `ProviderFormModal.vue` còn cờ tương tự và test của nó. Đây là code chết, nhưng nằm ngoài danh sách sửa của đợt này; làm riêng.
- **ADR 0169 mục 8** đã sửa: phần credential Muse đã nằm trong crate (`vendors/muse`), phần provider vẫn ở `vela-server`. Tham chiếu "mục 7.5" trong tài liệu đánh giá đổi thành mục 7.1.
- **Heuristic Muse trong `llm_config_tags`** đã bỏ từ ticket 09 (đã kiểm lại trong code).
- **Quyết định của chủ dự án.** Dòng cũ không chuyển được vẫn bị bỏ qua có cảnh báo, khởi động vẫn chạy (xem ticket 08).
