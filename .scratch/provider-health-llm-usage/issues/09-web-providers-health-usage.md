# 09: Web: badge, Ping, tab Usage

**What to build:** Trang Providers hiện health và nút Ping. Trang chi tiết LLM provider có tab Usage.

**Blocked by:** 07

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `components/providers/ProviderHealthBadge.vue`: chấm màu + nhãn Up/Degraded/Down/Unknown; tooltip hiện reason, checked_at tương đối, latency.
- [ ] `ProviderCatalogCard.vue` và `views/ProvidersView.vue`:
  - badge health;
  - nút Ping gọi `checkNow`, có trạng thái đang chạy, chống double click;
  - card LLM có dòng "24h: X tokens · Y req", lấy từ `GET /llm-usage?range=24h` một lần cho cả trang.
- [ ] Bộ lọc trên trang Providers: thêm lọc theo health (gửi `health=`).
- [ ] `api/llm-usage.ts`: `providerUsage(key, range, bucket)`, `summary(range)`.
- [ ] `pages/providers/ProviderDetailPage.vue`, tab **Usage** (chỉ cho `type = llm`):
  - 4 KPI: Requests, Input tokens, Output tokens, % usage không rõ;
  - biểu đồ cột xếp chồng input/output theo giờ (24h) hoặc ngày (7d/30d), dùng thư viện chart sẵn có của admin-web, không thêm dependency mới nếu đã có;
  - bảng theo model và theo source;
  - chọn range 24h/7d/30d;
  - trạng thái rỗng khi chưa có dữ liệu.
- [ ] Có nhãn VI/EN, dark/light.
- [ ] Test component: badge với 4 trạng thái; Ping gọi API; tab Usage render KPI từ dữ liệu giả; tab ẩn với provider không phải LLM.
- [ ] Chạy test web bằng `scripts/agent-test.sh`.

## Comments
