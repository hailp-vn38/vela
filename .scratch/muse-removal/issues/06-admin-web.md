# 06: Gỡ Muse khỏi admin-web

Status: ready-for-agent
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

## Comments
