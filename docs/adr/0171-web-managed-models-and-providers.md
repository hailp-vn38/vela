# ADR 0171 — Model, provider và provider mặc định quản lý trên web

Status: Chấp nhận, đã triển khai, 2026-12-21.
Supersedes: phần "mọi nơi cần chuẩn bị model gọi `prepare_models`" của [ADR 0076](0076-provider-owned-model-assets.md) (tải chỉ còn trên web và trong benchmark), và điều khoản "Agent không có Template dùng server defaults theo config" của [ADR 0073](0073-required-database-and-device-admission.md): server defaults chuyển từ file config vào DB. Thay luôn phần nguồn `config:` của [ADR 0086](0086-source-qualified-template-provider-bindings.md): binding Template chỉ còn provider DB hoặc model Gateway.

## Context

Provider hiện có hai nguồn: `[providers.*.instances]` trong file config và bảng `providers` trong DB. Provider mặc định của server nằm ở `[provider_defaults]`, chỉ trỏ được vào provider trong file và chỉ đổi được khi restart.

Model của provider local được tải ngầm ở ba nơi: lúc start (`ensure_declared_assets` tải model cho mọi adapter local khai trong file), lúc runtime manager build provider (`prepare_artifacts` gọi `prepare_models`), và trong benchmark. Admin không thấy tiến độ, không biết model nào đã có, và session đầu tiên có thể phải chờ tải hàng GB.

Hai nguồn provider dùng chung adapter registry, chung `provider_config::validate` và chung runtime manager, nên bỏ một nguồn không phải viết lại phần chạy provider.

## Decision

1. **Gói model.** Mỗi adapter local có đúng một gói model: thư mục `models/<dir>` ở một revision cố định (`ProviderAssetManager`). Ổ đĩa là nguồn sự thật: gói "đã tải" khi `resolve_assets_from(root)` của adapter thành công. Job tải chỉ giữ trong bộ nhớ, không có bảng DB.
2. **Tải model chỉ trên web.** API admin liệt kê gói, trạng thái (`not_installed`, `downloading`, `installed`, `failed`), tiến độ và các provider đang dùng; tải, hủy và xóa gói. Mỗi gói chỉ một job một lúc. Không xóa được gói còn provider dùng.
3. **Không còn tải ngầm.** Server không tải model lúc start. `prepare_artifacts` chỉ kiểm tra file; thiếu file thì báo `ArtifactsNotReady`. Benchmark là công cụ dòng lệnh riêng nên vẫn tự tải.
4. **Phải có model mới tạo được provider.** Tạo provider, hoặc đổi adapter của provider, bằng adapter local chưa có gói thì trả 409 `model_not_installed`. Trên web, adapter chưa có gói hiện mờ, không chọn được, kèm thông báo phải tải model trước.
5. **Provider chỉ nằm trong DB.** Bỏ `[providers]` và `[provider_defaults]` khỏi file config, bỏ nguồn `config:` khỏi code và khỏi các ref đang lưu. File config còn hai mục này thì server báo lỗi và dừng. Không có bước chuyển tự động từ file vào DB: admin tạo lại provider trên web.
6. **Provider mặc định trong DB.** Bảng `server_provider_defaults` lưu một provider mặc định cho mỗi loại `vad`, `asr`, `llm`, `tts`, cùng nguồn với binding của Template (provider DB, hoặc model Gateway cho `llm`). Mặc định dùng cho Agent không có Template và cho loại mà Template để trống. Admin chọn trên web. Admission đọc bảng trong cùng transaction với graph của Device, nên session mới dùng ngay giá trị mới, session đang chạy giữ nguyên ([ADR 0052](0052-effective-session-profile-is-immutable.md)). Không tắt hoặc xóa được provider đang là mặc định.
7. **Vision không có mặc định riêng.** Vision dùng runtime LLM đã nạp đầu tiên (theo khóa) có tag `vision`. Bảng mặc định không có dòng `vision`.
8. **Benchmark giữ provider trong file riêng.** Công cụ benchmark đọc `[providers]` và `[provider_defaults]` trong file config của nó (`DeclaredProviders`); server không đọc hai mục này.

## Thứ tự triển khai

1. Quản lý gói model trên web (mục 1–4, trừ phần bỏ tải lúc start vì provider trong file còn dùng).
2. Provider mặc định trong DB (mục 6). Trong lúc file config còn `[provider_defaults]`, loại chưa có dòng trong bảng dùng mặc định của file, và mặc định còn trỏ được tới provider `config:`.
3. Bỏ provider trong file config và bỏ tải model lúc start (mục 3, 5). Schema bỏ hẳn nguồn `config` (gộp vào `0001_initial.sql`, cột `gateway_model_ref`); DB cũ không được nâng cấp.
4. Helper test, file config và docker, tài liệu.

## Consequences

- Cài mới với DB trống: server vẫn start; session Voice nhận 503 cho tới khi admin tải model, tạo provider và chọn mặc định.
- Provider mặc định thiếu model lúc start không làm server dừng: provider đó không khả dụng và Provider Health báo thiếu model.
- Ai xóa file model bằng tay thì provider dùng gói đó không nạp được cho tới khi tải lại trên web.
- Nâng cấp từ bản cũ: tạo DB mới (DB cũ không được migrate), xóa `[providers]` và `[provider_defaults]` khỏi config, tạo lại provider trên web và chọn mặc định. Thư mục `models/` đã mount sẵn được nhận ngay, không phải tải lại.
- LLM của background agent không thuộc ADR này; xem [ADR 0172](0172-background-agents-use-server-default-llm.md).
