# 09: Admin Web: điều hướng và trang Tổng quan

Status: ready-for-agent

**What to build:** Admin thấy mục "Inference API" trong sidebar. Trang Tổng quan cho biết API đang bật hay tắt, base URL, cách kết nối bằng `curl`/Python/Node, và bảng model có thể sửa alias ngay tại chỗ. Ticket này cũng dựng phần khung dùng chung cho ticket 10 và 11: route, API client, types, i18n, tone hero và thanh tab con.

Xem spec: [Admin Web](../spec.md#admin-web) (ngôn ngữ thiết kế, trang Tổng quan), [Admin API](../spec.md#admin-api-appadmininference_api).

**Blocked by:** — (dựa trên contract trong spec; kiểm với server thật ở ticket 12)

## Chi tiết

**Khung dùng chung** (`apps/admin-web/src/`)
- `config/navigation.ts`: thêm `{ label: 'nav.inferenceApi', to: '/inference-api', icon: KeyRound }` vào nhóm `nav.group.infrastructure`, ngay sau `nav.llmGateway`. Cập nhật `components/SidebarContent.routes.test.ts` nếu nó liệt kê route con.
- `router/index.ts`: thêm ba route `inference-api`, `inference-api-keys`, `inference-api-usage`, lazy import, `meta.titleKey`. Ở ticket này hai trang sau là placeholder có hero và tab.
- `api/types/inference-api.ts`: `InferenceApiStatus`, `InferenceApiKey`, `CreatedInferenceApiKey`, `InferenceApiModel`, `InferenceApiUsage`. Field snake_case khớp spec. Counts dùng lại type của `api/llm-usage.ts`.
- `api/inference-api.ts`: object `inferenceApi` với `basePath = '/api/admin/inference-api'` gồm `status`, `listKeys`, `createKey`, `updateKey` (truyền `revision`), `revokeKey`, `listModels`, `setAlias`, `deleteAlias`, `usage`. Mọi hàm nhận `signal?`. Viết theo mẫu `api/llm-gateway.ts`.
- `i18n/inference-api.ts`: en và vi, spread vào `i18n/messages.ts` như `provider-usage.ts`. Thêm `nav.inferenceApi` cho cả hai ngôn ngữ.
- `components/admin/DirectoryHero.vue`: thêm tone `inference` vào union và CSS. Màu nhấn cyan→mint, khác tím của `gateway`, theo token màu đang dùng trong hero.
- `pages/inference-api/InferenceApiTabs.vue`: thanh tab con (Tổng quan · Keys · Usage) dùng `router-link`, gạch chân active, cuộn ngang được trên mobile.

**`pages/inference-api/InferenceApiPage.vue`**
- Hero:
  - tone `inference`, eyebrow "Infrastructure", tiêu đề "Inference API";
  - intro: "Cho công cụ bên ngoài gọi các Pool Model qua API tương thích OpenAI SDK.";
  - stats: Trạng thái (Bật/Tắt, icon `Power`), Key đang hoạt động (`KeyRound`), Model lộ ra (`Boxes`), Request 24h (`Activity`, lấy `usage?range=24h` totals; lỗi thì hiện "—").
  - Actions: "Tạo key" (`hero-primary`, `router.push` sang trang Keys với `?create=1` để ticket 10 mở modal) và "Làm mới" (`hero-ghost`, icon quay khi đang tải).
- Banner khi `enabled = false`:
  - panel viền amber, icon `TriangleAlert`;
  - tiêu đề "Inference API đang tắt", một dòng giải thích;
  - code block `[api]\ninference_api_enabled = true` có nút copy, ghi chú "Khởi động lại server sau khi đổi config".
- Lưới `lg:grid-cols-[minmax(0,1fr)_315px]`:
  - **Trái, panel "Models"**
    - Header: tiêu đề và subtitle "Các Pool Model đang bật có tag chat"; nút outline "Quản lý Pool Model" dẫn tới `llm-gateway-pools`.
    - Bảng gồm các cột:
      - chip vendor (`vendorMeta()` từ `pages/gateway/llmGatewayUi.ts`);
      - API Model Id (mono, nút copy hiện khi hover hoặc focus dòng);
      - Alias: chip mono, hoặc nút ghost nhỏ "+ Đặt alias";
      - Display name;
      - tags (tối đa 2 chip, phần còn lại là `+n`);
      - `ActionMenu` (Sửa alias, Xoá alias, Mở Pool Model → `llm-gateway-model-editor`).
    - Sửa alias inline:
      - input mono cao bằng dòng, autofocus, lowercase tự động;
      - validate realtime theo `^[a-z0-9][a-z0-9._-]{0,63}$`, viền đỏ và chú thích khi sai;
      - Enter để lưu, Esc để huỷ, nút ✓/✕ cho chuột;
      - đang lưu thì input disabled và có spinner nhỏ;
      - 409 `alias_conflict` hoặc 422 hiện thông báo ngay dưới ô, không bằng toast.
    - Xoá alias: `ConfirmDialog` destructive: "Client đang dùng alias `smart` sẽ nhận lỗi model_not_found."
    - Dưới `md`: mỗi model là một thẻ (vendor chip và id ở dòng đầu, alias và tags ở dòng hai, menu ở góc).
    - Empty state: icon `Boxes`, "Chưa có Pool Model nào lộ ra", nút "Thêm Pool Model" dẫn tới LLM Gateway.
  - **Phải**
    - Panel "Kết nối": Base URL `window.location.origin + base_path` (mono + copy); dòng phụ "Header: `Authorization: Bearer <key>`".
    - Panel "Quickstart":
      - `Tabs` gồm `curl` · `Python` · `Node`;
      - code block mono, nền `bg-surface` đậm hơn panel, bo góc, cuộn ngang nội bộ, nút copy góc trên phải;
      - snippet dùng base URL thật, model là alias đầu tiên hoặc model id đầu tiên, key là `$INFERENCE_API_KEY`; Python và Node dùng OpenAI SDK với `base_url`/`baseURL`;
      - không có model nào thì dùng placeholder `<model-id>`.
- Loading: skeleton `card-shimmer` cho hero stats, bảng 4 dòng và hai panel phải.
- Lỗi tải: panel lỗi có nút "Thử lại"; không để trang trắng.

## Acceptance

- [ ] Sidebar có "Inference API" (en/vi) ngay sau LLM Gateway, active ở cả ba route con.
- [ ] Ba route mở được; tab con active đúng route.
- [ ] Trang Tổng quan hiện đúng trạng thái, banner khi tắt, base URL, ba tab quickstart có nút copy hoạt động.
- [ ] Bảng model: sửa alias inline (validate, Enter/Esc, hiện lỗi 409 tại chỗ), xoá qua confirm, chuyển sang dạng thẻ dưới `md`.
- [ ] Empty state, skeleton và trạng thái lỗi có test.
- [ ] Vitest cho `api/inference-api.ts` (đúng method, path, body, `If-Match`) và cho trang (mock API).
- [ ] `scripts/agent-test.sh web test`, `web typecheck`, `web build` pass.

## Comments
