# LLM Gateway

LLM Gateway là runtime **nội bộ** cho phép Provider LLM dùng tài khoản OAuth/phiên của nhà cung cấp, gom thành pool và tự làm mới token. Nó **không** mở proxy `/v1` công khai (bề mặt `/v1` là [Inference API](../api/inference-api.md), khác hoàn toàn). Thiết kế: [ADR 0130](../adr/0130-internal-llm-gateway-oauth-account-pools.md); luồng gọi đang được thiết kế lại theo [ADR 0156](../adr/0156-gateway-call-owns-refresh-and-failover.md) (Proposed) và [llm-gateway-call-redesign](../llm-gateway-call-redesign.md).

## 1. Khi nào dùng

- Muốn dùng gói thuê bao/tài khoản thay vì API key trả theo token, hoặc gom nhiều tài khoản để chia tải và chịu lỗi.
- Cần failover giữa tài khoản khi gặp 401/429 **trước khi** có token đầu tiên được phát.
- Dùng cho voice LLM, Jobs, tác vụ Muse.

Nếu chỉ có API key thường, dùng adapter `openai` trực tiếp ([providers](providers.md)).

## 2. Nhà cung cấp

| Vendor | Cách kết nối | Ghi chú |
| --- | --- | --- |
| `anthropic` | OAuth | Header OAuth bắt buộc do gateway tự gắn |
| `openai_codex` | OAuth | |
| `gemini` | OAuth | |
| `github_copilot` | OAuth (device/poll) | |
| `muse` | **Dán cookie phiên** (`cookie_paste`) | Không có đăng nhập tương tác; cookie bị upstream báo unauthorized sẽ bị từ chối ngay khi nhập; upstream không tới được thì vẫn nhập được và sẽ gia hạn sau |

Danh sách: `GET /api/admin/llm-gateway/vendors`.

## 3. Chuẩn bị

1. Khóa mã hóa credential đã sẵn sàng (token tài khoản được mã hóa AES-256-GCM, `scope = gateway_account:<account_key>`). Mất khóa thì mọi tài khoản phải đăng nhập lại.
2. Studio → **LLM Gateway**.

## 4. Kết nối tài khoản

**OAuth:** chọn vendor → bắt đầu (`POST /llm-gateway/oauth/start`) → hoàn tất đăng nhập ở trình duyệt (callback `GET /llm-gateway/oauth/callback`, hoặc `…/sessions/{id}/complete`; thiết bị dùng `…/poll`).

**Muse:** `POST /llm-gateway/accounts/cookie-import` với cookie phiên. Gateway tự gia hạn session và URL WebSocket Hatch VM nền; trình duyệt headless chỉ dùng để đọc URL WebSocket, không bao giờ để đăng nhập.

Quản lý: `GET /llm-gateway/accounts`, `PATCH/DELETE /accounts/{account_key}`, `POST …/refresh` (làm mới token), `GET|POST …/quota`, `POST …/clear-cooldown`, `GET /llm-gateway/quotas`.

## 5. Pool và model

Mỗi vendor có một **pool** gồm các tài khoản; xem pool và model của vendor tại `GET /llm-gateway/pools/{vendor}`.

Model dùng qua gateway là một dòng trong `llm_gateway_models`, định danh bằng **Model Ref** `<vendor>/<model>` với mã vendor ngắn: `cc` (Anthropic), `cx` (OpenAI Codex), `gm` (Gemini), `gh` (GitHub Copilot), `mu` (Muse). Ví dụ: `cx/gpt-6-luna`. Model Ref có thể kèm `@<account_key>` để ghim một tài khoản; vendor của tài khoản phải trùng vendor trong ref.

| Model Ref | Ý nghĩa |
| --- | --- |
| `<vendor>/<model>` | Gọi qua pool của vendor: chọn tài khoản khỏe, failover khi lỗi |
| `<vendor>/<model>@<account_key>` | Luôn dùng một tài khoản |

Quản lý model qua Admin API: `GET|POST /llm-gateway/models`, `PUT|DELETE /llm-gateway/models/{id}` (`{id}` là id của dòng). `PUT` thay toàn bộ dòng, kể cả trạng thái bật/tắt. Model tắt không gọi được: lời gọi bị từ chối trước khi tới upstream. Xóa model đang có alias Inference API bị từ chối với `409 gateway_model_aliased`; xóa alias trước.

Agent, template, tin tức, knowledge và cài đặt nền chọn model bằng provider ref `gateway:<model ref>`, ví dụ `gateway:cx/gpt-6-luna`. Ref này chỉ đọc cấu hình từ `llm_gateway_models`, không đọc bảng `providers` hay file config. Dùng model trong Inference API: xem [inference-api](../api/inference-api.md).

Cấu hình `openai` (adapter của provider thường) không còn nhận gateway binding; dùng model gateway bằng provider ref `gateway:<model ref>`.

## 6. Cách gateway chọn và phục hồi

- Chọn tài khoản trong RAM (`0 ms`) từ snapshot đã giải mã sẵn; không truy cập database ở đường gọi.
- Làm mới token **ngoài luồng** (single-flight, margin gia hạn 30 phút với Muse), tài khoản Muse cookie tự thoát `reauth_required` tạm thời, lỗi gia hạn tạm thời vào cooldown 60 giây.
- Khi gọi lỗi **trước khi phát token**: `401` → làm mới đúng một lần rồi thử lại tài khoản đó; với model ref không ghim tài khoản thì xoay sang tối đa `MAX_POOL_FAILOVER_ATTEMPTS` tài khoản khỏe khi gặp `401`, `429` hoặc lỗi transport tạm thời.
- Sau khi đã phát token thì **không retry** (giữ tính xác định của stream, [ADR 0023](../adr/0023-zero-provider-retries.md)).
- Trạng thái cooldown/unauthorized chỉ nằm trong RAM; ADR 0156 đề xuất tách riêng khỏi bản ghi DB.

## 7. Giám sát và xử lý

| Dấu hiệu | Xử lý |
| --- | --- |
| Tài khoản `reauth_required` | Đăng nhập lại (OAuth) hoặc dán cookie mới (Muse) |
| Hết quota / 429 | Xem `GET /llm-gateway/quotas`; thêm tài khoản vào pool; chờ cooldown hoặc `clear-cooldown` |
| Mọi tài khoản trong pool bị cooldown | Provider lỗi; xem `providers/health` |
| Sau import backup sang deployment khác khóa | Credential không đọc được; gateway account chuyển `reauth_required`, kết nối lại |
| Lượng dùng | `GET /llm-usage`, `/providers/{key}/usage` |

Backup: bảng `llm_gateway_accounts` và `llm_gateway_models` nằm trong System Backup; credential vẫn mã hóa ([backup](../operations/backup-restore-upgrade.md)). Nhập một backup cũ sẽ chạy lại migration dữ liệu, nên ref cũ được chuyển sang `gateway:<model ref>`.

## 8. Bảo mật

- Token tài khoản chỉ ở dạng mã hóa trong database; trong RAM ở dạng giải mã và không được ghi log.
- Gateway không có endpoint proxy công khai nên không thể bị dùng làm relay từ ngoài.
- Cookie/phiên của tài khoản thật tương đương mật khẩu: giữ quyền Admin chặt, bật HTTPS ([security-hardening](../operations/security-hardening.md)).
- Tuân thủ điều khoản của nhà cung cấp khi dùng tài khoản thuê bao qua gateway.

## 9. Muse Task

Tác vụ nền dùng Muse (`cloud_worker`) có runbook riêng và báo cáo validation: [muse-task-runbook](../providers/muse-task-runbook.md), [muse-task-settings-upgrade](../muse-task-settings-upgrade.md), [muse-task-tool-design](../muse-task-tool-design.md).
