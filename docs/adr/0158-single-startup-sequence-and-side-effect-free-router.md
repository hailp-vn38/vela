# ADR 0158 — Một chuỗi khởi động duy nhất, dựng router không khởi chạy task

Status: Accepted, 2026-11-21.
Keeps: [ADR 0057](0057-database-enabled-startup-dependency.md), [ADR 0061](0061-deployment-owned-secret-resolution.md), [ADR 0066](0066-single-owner-db-and-bounded-runtime-lifecycle.md), [ADR 0071](0071-versioned-provider-runtime-manager.md), [ADR 0076](0076-provider-owned-model-assets.md).

## Context

Trong `app/mod.rs` có ba bản sao của chuỗi khởi động: `startup_with_lifecycle_and_secret_resolver` (production), `managed_startup` (`[provider_runtime]`) và `bootstrap_with_providers_and_secret_resolver` (test). Mỗi bản tự lặp lại khoảng 10 bước, và chúng đã lệch nhau:

- Đường test bỏ qua chuẩn bị model file và builtin speaker. Đây là điều cố ý, nhưng không có chỗ nào ghi lại lý do.
- Đường production chạy `recover_wiki_conversations`, một bước ghi vào database, trước `config.validate()`. Vì vậy config sai vẫn sửa database rồi mới báo lỗi.

Ngoài ra, `router_with_state` không chỉ dựng router mà còn khởi chạy health scheduler, notification workers, gateway refresh, reminder scheduler, wiki sync và system live. Có 26 file test gọi hàm này, nên dựng router trong test cũng chạy luôn các scheduler đó. `AppState` giữ ba cờ atomic riêng để tránh khởi chạy hai lần.

Lỗi khởi động cũng mất ngữ cảnh: khoảng 11 chỗ đổi mọi lỗi thành `BootstrapError::Provider`, và lỗi chuẩn bị Admin auth bị báo thành `DatabaseError::Unavailable`.

## Decision

1. **`app::Startup` là interface khởi động duy nhất.** Mặc định dùng provider của deployment, secret từ environment, và lifecycle lấy từ `shutdown.grace_ms`. Có ba builder: `with_lifecycle`, `with_secret_resolver` và `with_providers`. Thứ tự các bước cố định: validate config → mở database → khôi phục wiki conversations → provider → services → background → router.
2. **Seam duy nhất là nguồn provider**, có hai giá trị: `Deployment` (local, hoặc managed khi có `[provider_runtime]`) và `Injected(ProviderSet)`. Chỉ `Deployment` validate config, chuẩn bị model file và nạp builtin speaker. Lý do: provider được inject thay thế phần khai báo provider trong config, nên config đó không còn là một mô tả đầy đủ để kiểm tra.
3. **Dựng router không có side effect ngoài việc wiring.** `router_with_state` chỉ wire các dịch vụ dẫn xuất (System MCP, wiki engine, Knowledge MCP) rồi mount route. Mọi task chạy lâu nằm trong `app::start_background`, hàm này idempotent nhờ một cờ duy nhất `background_started`. Test nào cần scheduler thì tự gọi hàm này.
4. **`BootstrapError` nói rõ bước nào hỏng**, qua các biến thể `Config`, `Provider(ProviderStartupFailure)`, `StartupTask`, `AdminAuth` và các biến thể sẵn có. `ProviderStartupFailure` chỉ mang định danh (provider key, kind/key) và không mang text lỗi của provider, vì text đó có thể chứa credential đã resolve.
5. **OTA route luôn được mount**, cả hai cách viết (có và không có `/` cuối). Policy enrollment do handler quyết định. Trước đây khi tắt enrollment, `/voice/ota/` vẫn phục vụ Device đã đăng ký, còn `/voice/ota` trả 404.

## Considered Options

- **Giữ ba hàm, rút phần chung ra helper:** ít thay đổi interface hơn, nhưng thứ tự các bước vẫn phải được giữ đồng bộ bằng tay ở ba nơi.
- **Validate cả config của nguồn inject:** không làm được, vì default trỏ tới provider `test` không được khai báo trong config.
- **Giữ `router_with_state` khởi chạy task, thêm cờ tắt cho test:** vẫn để side effect là mặc định, và thêm một tham số mà mọi caller phải biết.

## Consequences

- Các hàm `application`, `startup`, `startup_with_lifecycle*`, `router_with_providers`, `bootstrap_with_providers_and_secret_resolver`, `new_lifecycle*` bị xoá. Caller dùng `Startup` hoặc `RuntimeLifecycle::from_config`. `bootstrap_with_providers` được giữ lại làm lối vào ngắn cho test.
- Code khởi động nằm ở `app/startup.rs`; `app/mod.rs` chỉ còn router, health và ready.
- Khi tắt enrollment, `/voice/ota` giờ trả cùng kết quả với `/voice/ota/`.
