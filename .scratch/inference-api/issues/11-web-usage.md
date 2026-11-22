# 11: Admin Web: trang Usage

Status: ready-for-agent

**What to build:** Admin xem Inference API đã được dùng bao nhiêu theo thời gian, theo key và theo model, và lọc theo một key.

Xem spec: [Admin Web, trang Usage](../spec.md#admin-web), [Admin API usage](../spec.md#admin-api-appadmininference_api).

**Blocked by:** 09

## Chi tiết

**Component chung**
- Tách phần vẽ cột chồng input/output tokens trong `components/providers/ProviderUsagePanel.vue` (khoảng dòng 138-141) thành `components/usage/UsageBarChart.vue`. Props: `series`, `bucket`, `locale`.
- `ProviderUsagePanel.vue` chuyển sang dùng component mới. Test hiện có của panel phải pass, giao diện không đổi.
- Chart:
  - SVG responsive theo chiều rộng panel, chiều cao 220px (180px trên mobile);
  - 2 màu tokens input/output dùng biến màu có sẵn, có chú thích màu phía trên;
  - lưới ngang mờ, nhãn trục Y rút gọn (`12K`, `1.2M`), nhãn trục X thưa dần theo số bucket;
  - hover hoặc focus một cột thì hiện tooltip (thời gian, input, output, requests, lỗi);
  - cột có `aria-label` để đọc bằng bàn phím.

**`pages/inference-api/InferenceApiUsagePage.vue`**
- Hero (tone `inference`, tiêu đề "Usage") và `InferenceApiTabs`.
- Thanh công cụ, dính dưới tab khi cuộn:
  - segmented control `24h · 7 ngày · 30 ngày` (bucket tự chọn: 24h → hour, còn lại → day);
  - select "Key": Tất cả, rồi từng key, key đã thu hồi có hậu tố "(đã thu hồi)" màu muted.
  - Range và `key_id` đồng bộ với query URL, để reload hoặc chia sẻ link giữ nguyên bộ lọc.
- Hàng KPI 4 thẻ, mỗi thẻ có nhãn nhỏ uppercase, số lớn, dòng phụ:
  - Requests;
  - Tỉ lệ lỗi: `failures / requests`, màu amber khi > 5%, đỏ khi > 20%;
  - Input tokens: dòng phụ là cached tokens;
  - Output tokens: dòng phụ là reasoning tokens.
  - Số rút gọn, tooltip số đầy đủ theo locale.
  - Có `unknown_usage > 0` thì gắn chú thích nhỏ "n request không có số token".
- Panel biểu đồ: `UsageBarChart`.
- Hai panel breakdown cạnh nhau trên `lg`, xếp dọc trên màn nhỏ:
  - **Theo key**: tên (key thu hồi có badge), requests, tổng tokens, thanh tỉ lệ ngang theo phần trăm tổng tokens. Click dòng thì đặt bộ lọc key; dòng đang lọc được highlight.
  - **Theo model**: API Model Id (mono), requests, tổng tokens, thanh tỉ lệ.
  - Tối đa 10 dòng, phần còn lại gộp thành "Khác (n)".
- Đổi range hoặc key thì giữ dữ liệu cũ mờ đi và hiện skeleton nhẹ trên chart, không nháy trắng. Huỷ request cũ bằng `AbortController`.
- Empty state: chưa có dữ liệu trong khoảng thì hiện "Chưa có lượt gọi nào trong khoảng này" với nút "Xem hướng dẫn kết nối" về trang Tổng quan; KPI vẫn hiện 0.

## Acceptance

- [ ] `ProviderUsagePanel` dùng `UsageBarChart` và test cũ pass.
- [ ] Đổi range gọi đúng `range`/`bucket`; lọc key gọi đúng `key_id`; query URL đồng bộ hai chiều.
- [ ] Click dòng ở bảng "Theo key" thì đặt bộ lọc.
- [ ] Tỉ lệ lỗi đổi màu theo ngưỡng; có chú thích `unknown_usage`.
- [ ] Tooltip chart hoạt động bằng chuột và bàn phím.
- [ ] Empty state, loading khi đổi bộ lọc và huỷ request cũ có test.
- [ ] `scripts/agent-test.sh web test`, `web typecheck`, `web build` pass.

## Comments
