# 08: Web: `useProviderHealth` và `ProviderSelect`

**What to build:** Một composable làm nguồn health duy nhất và một component select dùng chung. Component này thay 8 ô chọn provider, ẩn provider không hoạt động.

**Blocked by:** 07

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `apps/admin-web/src/api/types/providers`: thêm `HealthEntry` và field `health` cho provider. `api/providers.ts` thêm `health()` và `checkHealth(key)`.
- [ ] `composables/useProviderHealth.ts`:
  - đọc `provider_health` từ `useSystemLive()`; nếu không có thì `GET /providers/health` khi mount;
  - trả `healthOf(key)`, `isSelectable(key)`, `checkNow(key)`. `isSelectable` là false cho `down`/`disabled`.
- [ ] `components/providers/ProviderSelect.vue`, props `kind`, `modelValue`, `options`, `valueKey`, có `v-model`. Hành vi:
  1. ẩn `Down` và disabled;
  2. `Degraded`/`Unknown` vẫn hiện, kèm chấm vàng/xám;
  3. giá trị đang chọn luôn hiện; nếu `Down` thì hiện cảnh báo đỏ dưới select;
  4. có công tắc "Hiện cả provider không hoạt động";
  5. tooltip hiện reason, checked_at, latency.
  Có nhãn VI/EN trong `i18n`, dark/light theo style hiện có.
- [ ] Thay select ở:
  - `components/templates/TemplateFormDialog.vue:227`, `TemplateConfigurationPanel.vue`, `pages/templates/TemplateDetailPage.vue`
  - `pages/background/SubagentCreateModal.vue:292`
  - `pages/background/BackgroundProvidersPage.vue:211,278,312`
  - `pages/background/BackgroundAgentDetailPage.vue:794,1113`
  Giữ nguyên các thuộc tính `data-*` mà test hoặc e2e đang dùng.
- [ ] Test:
  - `ProviderSelect.test.ts` cho 5 hành vi;
  - `useProviderHealth.test.ts` cho nguồn stream và fallback REST;
  - test hiện có của các trang trên vẫn qua.
- [ ] Chạy test web bằng `scripts/agent-test.sh` (tra mục web trong script).

## Comments
