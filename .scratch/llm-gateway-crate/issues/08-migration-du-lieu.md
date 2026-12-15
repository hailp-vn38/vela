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
