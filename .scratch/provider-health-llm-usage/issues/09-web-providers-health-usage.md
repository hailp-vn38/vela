# 09: Web: badge, Ping, tab Usage

**What to build:** Trang Providers hiện health và nút Ping. Trang chi tiết LLM provider có tab Usage.

**Blocked by:** 07

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `components/providers/ProviderHealthBadge.vue`: chấm màu + nhãn Up/Degraded/Down/Unknown; tooltip hiện reason, checked_at tương đối, latency.
- [x] `ProviderCatalogCard.vue` và `views/ProvidersView.vue`:
  - badge health;
  - nút Ping gọi `checkNow`, có trạng thái đang chạy, chống double click;
  - card LLM có dòng "24h: X tokens · Y req", lấy từ `GET /llm-usage?range=24h` một lần cho cả trang.
- [x] Bộ lọc trên trang Providers: thêm lọc theo health (gửi `health=`).
- [x] `api/llm-usage.ts`: `providerUsage(key, range, bucket)`, `summary(range)`.
- [x] `pages/providers/ProviderDetailPage.vue`, tab **Usage** (chỉ cho `type = llm`):
  - 4 KPI: Requests, Input tokens, Output tokens, % usage không rõ;
  - biểu đồ cột xếp chồng input/output theo giờ (24h) hoặc ngày (7d/30d), dùng thư viện chart sẵn có của admin-web, không thêm dependency mới nếu đã có;
  - bảng theo model và theo source;
  - chọn range 24h/7d/30d;
  - trạng thái rỗng khi chưa có dữ liệu.
- [x] Có nhãn VI/EN, dark/light.
- [x] Test component: badge với 4 trạng thái; Ping gọi API; tab Usage render KPI từ dữ liệu giả; tab ẩn với provider không phải LLM.
- [x] Chạy test web bằng `scripts/agent-test.sh`.

## Comments

### Implementation log

- Thêm health badge, Ping có trạng thái đang chạy, lọc server-side theo health và một lần tải summary 24h cho danh sách provider.
- Thêm API usage, tab Usage riêng cho LLM với KPI, stacked SVG chart, breakdown theo model/source và range 24h/7d/30d.
- Validation: focused 5 files / 32 tests PASS; `scripts/agent-test.sh web typecheck` PASS; `scripts/agent-test.sh web test` PASS 122 files / 771 tests.
- Lần chạy full web đầu tiên có 1 assertion accessibility ở `CatalogLoading.test.ts`: thông báo lỗi summary mới nhận `role=status` trước skeleton. Đổi sang `aria-live=polite`; lần chạy lại toàn bộ PASS.
