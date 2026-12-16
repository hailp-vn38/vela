# 03: Crate `llm-gateway` từ `services/llm_gateway`

Status: resolved

**What to build:** `services/llm_gateway` trở thành `crates/llm-gateway`, kèm repo `database/llm_gateway/accounts.rs`, truy vấn `list_llm_configs` và `unix_seconds`. `vela-server` giữ `services::llm_gateway` làm re-export.

Xem spec: [Crate `llm-gateway`](../spec.md#crate-llm-gateway) và mục 7.4–7.5 của tài liệu đánh giá. Invariant G3.

**Blocked by:** 02

## Chi tiết

- `load_bound_providers` vẫn đọc bảng `providers` (cách "đơn giản" ở mục 7.5 bước 2). Issue 08 mới đổi nguồn.
- `database/llm_gateway/pools.rs`, trừ `list_llm_configs`, đi theo `services/pool_models` và ở lại `vela-server`.
- Feature `test-support` mở `FakeOAuthVendorDriver`, `GatewayRecords`, `GatewayLeases::replace_records`.
- Test của `services/llm_gateway/tests*` chuyển vào crate. Test nào cần DB của `vela-server` thì chuyển sang `crates/llm-gateway/tests/` và dựng schema tối thiểu, hoặc ở lại `vela-server` nếu cần toàn bộ migration. Ghi lựa chọn vào Comments.
- Chuyển code, không đổi hành vi.

## Acceptance

- [ ] `crates/llm-gateway` không phụ thuộc `vela-server` (G3).
- [ ] `scripts/agent-test.sh package llm-gateway` pass.
- [ ] `scripts/agent-test.sh package vela-server` pass.

## Comments

- Vị trí test (seam: API nội bộ của gateway, không đổi): 40 test trong `services/llm_gateway/tests*` và `vendors/muse/*/tests.rs` chuyển nguyên vào `crates/llm-gateway/src/tests*`. Chúng là unit test cần truy cập `pub(crate)` của hub và leases, nên không chuyển sang `crates/llm-gateway/tests/`. Kết quả trước và sau khi chuyển đều là 40 pass trong gateway, cộng 2 test mới.
- Test cần DB của vela-server: `tests.rs` (`test_hub_with_fakes`), `muse_runtime.rs`, `oauth.rs` và các file dùng `test_hub_with_fakes` từng gọi `Database::connect`, tức là chạy toàn bộ migration của vela-server. Không chuyển migration. `tests.rs` có `test_pool()` dựng schema tối thiểu trong bộ nhớ: bảng `providers` (chỉ các cột gateway truy vấn: id, key, name, type, config_json) và `llm_gateway_accounts` (DDL cuối sau 0138, 0139, 0140, kèm index). Rủi ro: schema này là bản sao, nên nếu migration đổi cột hoặc ràng buộc của `llm_gateway_accounts` thì phải cập nhật `TEST_SCHEMA`.
- Test ở lại vela-server (không thuộc `services/llm_gateway/tests*`): `providers/llm/gateway/tests.rs`, `providers/llm/gateway/muse/tests/*`, `app/admin/llm_gateway/tests.rs`, `services/task_flow/model_gateway/tests/runtime.rs`, `services/pool_models/tests.rs`. Chúng gọi gateway qua API và dùng `FakeOAuthVendorDriver`, nên dev-dependency `llm-gateway` bật feature `test-support`. Không sửa phần so sánh của chúng.
- Test mới, viết trước khi chuyển code (đỏ: `store` và `test_pool` chưa tồn tại): `g3_manifest_does_not_depend_on_vela_server` (G3) và `list_llm_configs_returns_only_llm_rows_in_id_order` (truy vấn chuyển sang crate).
- `impl From<GatewayCallError> for LlmError` chuyển vào `crates/llm-gateway/src/llm_error.rs`. Sau khi tách, cả hai kiểu đều là kiểu ngoài với vela-server, nên luật mồ côi (E0117) cấm impl ở `providers/llm/gateway/provider/mod.rs`. Crate thêm dependency `llm-types`, G3 cho phép. Ticket 04 không còn phải chuyển impl này.
- `database/llm_gateway/pools.rs` (trừ `list_llm_configs`) chuyển thành `services/pool_models/store.rs`, theo mục 7.5 bước 3. `unix_seconds` được chép vào `crate::clock`, theo bước 4. `database::unix_seconds` của vela-server không đổi.
- `services/mod.rs` giữ `pub use ::llm_gateway;` làm re-export. `database/llm_gateway` bị gỡ hoàn toàn.
- Visibility: vela-server dùng nhiều item trước đây là `pub(crate)`, nên chúng được nâng lên `pub`: `browser_bootstrap`, `UpstreamFailureKind`, `BootstrappedMuseSession` và `apply_to`, `DEFAULT_USER_AGENT`, `WSS_EXPIRY_BUFFER_SECS`, `is_wss_valid`, `fetch_wss_from_cookie_http`, `extract_wss_via_browser`, `ANTIGRAVITY_USER_AGENT`, `persist_muse_runtime_credential`, `run_pinned`, `LoadedGatewayAccount`. Các seam chỉ dùng cho test (`acquire_lease`, `report_outcome` của hub, `GatewayRecords.accounts`, `GatewayLeases.records`, `rebuild_vendor_index`) cũng là `pub`. ~~Rust không gate được visibility của field theo feature, nên các field này `pub` không điều kiện.~~ **Sai, đã sửa khi review:** một `#[cfg]` trên field hoặc hàm gate được. Xem mục "Review llm-gateway-crate" bên dưới. Chỉ `FakeOAuthVendorDriver` và hai method của hub được gate bằng `cfg(any(test, feature = "test-support"))`, giống crate `browser`.
- Không đổi hành vi: thay đổi chỉ là đường dẫn, visibility, harness test và vị trí impl trên. Logic, tên test và các phần so sánh không đổi.
- Kết quả: `package llm-gateway` 42 pass; `check llm-gateway` và `check vela-server` pass; `package vela-server` pass.

### Review llm-gateway-crate (đợt sửa lỗi review)

- **Test-support (sửa cho đúng).** `GatewayRecords` và `replace_records` không gate được bằng `#[cfg]` trên item, vì hub và `GatewayLeases` dùng chúng trong production (`hub.rs`). Cách làm: module `leases` thành `mod` riêng tư; `GatewayRecords` chỉ được re-export ở `lib.rs` dưới `cfg(any(test, feature = "test-support"))`; `replace_records` và `records_snapshot` chỉ có dưới cùng cfg; production cài snapshot qua `install_records` (`pub(crate)`); field `records` thành `pub(crate)`. Test `vela-server` đổi sang `records_snapshot()` và `::llm_gateway::GatewayRecords`.
- **Visibility wire.** `wire::record_call_detail` không còn re-export, vì không ai dùng qua re-export. **Lệch khỏi brief:** `GatewayCallStream.detail_sink`, `new_call_detail_sink`, `take_call_detail`, `drain_next_sse_line`, `ActivityThrottle`, `http_client` vẫn `pub`, vì `vela-server` dùng (`route.rs`, `collect.rs`, `gateway_llm.rs`, `openai/responses.rs`, `muse_ops.rs`, `muse_provider.rs`). Brief nói không có caller ngoài crate là sai với các mục này.
- **Tên `as_config_string`.** Không xóa: hàm vẫn được `Display`, serde (`From<GatewayBinding> for String`) và thông báo lỗi lease dùng. Đổi tên thành `to_binding_string`; doc không còn trích `config_json.gateway_binding`.
- **Nhánh `pool:` chết** trong `to_account_view` đã bỏ. `load_bound_providers` chỉ tạo khóa `account:`, nên nhánh này không bao giờ khớp.
- **G3.** Test `g3_manifests_depend_only_on_allowed_workspace_crates` kiểm cả manifest `llm-types` và `secrets`: mỗi crate chỉ phụ thuộc các crate workspace được phép.
- **Còn lại (theo dõi sau):** `leases/mod.rs` (807 dòng) đã quá 400 dòng trước đợt này, cần tách submodule.
