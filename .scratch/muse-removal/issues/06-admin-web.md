# 06: Gỡ Muse khỏi admin-web

Status: resolved
Type: task
Blocked by: 04

Spec: [muse-removal](../spec.md)

## Việc cần làm

- `api/types/llm-gateway.ts`: bỏ `'muse'` khỏi kiểu vendor.
- `pages/gateway/llmGatewayUi.ts`: bỏ mục `muse`. Nếu giao diện dán cookie chỉ Muse dùng thì xoá luôn nhánh đó trong modal OAuth.
- `i18n/messages.ts`: xoá các khoá `llmGateway.oauthModal.cookie*` (cả EN lẫn VI) và bỏ "Muse AI" khỏi `oauthModal.description`.
- `components/admin/ProviderFormModal.vue` và `pages/providers/ProviderCreatePage.vue` (`KNOWN_GATEWAY_VENDORS`): bỏ `'muse'`.
- `pages/background/SubagentCreateModal.vue`: bỏ `cloud_worker`.
- Test: `LlmGatewayPage.test.ts`, `BackgroundPage.test.ts`.

## Kiểm tra

- Chạy type-check, test và build của admin-web.

## Answer

- `api/types/llm-gateway.ts`: bỏ `'muse'` khỏi `GatewayVendor`, bỏ `'cookie_paste'` khỏi `OAuthLoginMode` (backend sau ticket 04 chỉ còn `pkce` và `device_code`), xoá `ImportCookieAccountInput`.
- `api/llm-gateway.ts`: xoá `importCookieAccount` (gọi route `accounts/cookie-import` đã bị gỡ ở ticket 04).
- `pages/gateway/OAuthLoginModal.vue` và `pages/gateway/LlmGatewayConnectPage.vue`: xoá nhánh dán cookie (state, `handleImportCookies`, nhánh sớm trong `handleStartOAuth`, ô nhập cookie, nhãn nút gửi, dòng gợi ý bước 2, badge "Cookie"). Phần còn lại giữ nguyên.
- `pages/gateway/llmGatewayUi.ts`: bỏ mục `muse` trong `VENDOR_META` và nhánh `cookie_paste` trong `loginModeLabel`.
- `i18n/messages.ts`: xoá 4 khoá `llmGateway.oauthModal.cookie*` (EN và VI); bỏ "Muse AI" khỏi `oauthModal.description` (EN và VI).
- `components/admin/ProviderFormModal.vue`, `pages/providers/ProviderCreatePage.vue`: bỏ `'muse'` khỏi danh sách vendor gateway.
- `pages/background/SubagentCreateModal.vue`: bỏ `cloud_worker` khỏi `RESERVED_IDS`.
- Test `pages/gateway/LlmGatewayPage.test.ts`: bỏ fixture vendor và account Muse, bỏ test "connects Muse from pasted cookies", bỏ import `useNotifyState` chỉ test đó dùng, đổi số pool 3 thành 2 ở hai assertion.
- Test `pages/background/BackgroundPage.test.ts`: bỏ test "configures Muse Task ...".
- Lệnh đã chạy (qua `scripts/agent-test.sh`):
  - `web typecheck`: PASS, trước và sau thay đổi. Sau khi xoá `importCookieAccount` thì typecheck đỏ đúng 3 chỗ gọi (OAuthLoginModal, LlmGatewayConnectPage, LlmGatewayPage.test.ts); sau khi sửa thì xanh.
  - `web test`: PASS, 137 file, 867 test (trước là 869; giảm 2 test chỉ dành cho Muse).
  - `web build`: PASS.
- Chưa làm hoặc chưa kiểm chứng:
  - `i18n/messages.ts` khoá `llmGateway.connectPage.subtitle` (EN và VI) vẫn nhắc dán cookie. Khoá này không nằm trong danh sách ticket nên để nguyên, cần quyết định riêng.
  - `api/errors.ts` vẫn có thông báo mã lỗi nhắc "cookie" (`invalid_token_bundle`, `oauth_exchange_failed`, `oauth_callback_invalid`). Để nguyên vì không rõ mã nào backend còn trả.
  - `docs/api.md` câu "Không có cookie-auth flow trong client" vẫn đúng, không sửa.
  - Chưa chạy `web e2e` và chưa kiểm tra trên trình duyệt. Ticket chỉ yêu cầu type-check, test và build.
- Fix round 2 (mục G): **lệch so với ticket.** `cloud_worker` được đưa lại vào `RESERVED_IDS` (đã bỏ ở trên), để khớp server: `valid_custom_subagent_id` nay từ chối id này khi tạo sub-agent (400 `invalid_agent_id`), nên không thể tạo một sub-agent mà lần tải sau sẽ bị bỏ. Có test server (`tests/background_http/subagents_jobs.rs`) và test admin-web mới `pages/background/SubagentCreateModal.test.ts` (2 test, PASS).

## Comments
