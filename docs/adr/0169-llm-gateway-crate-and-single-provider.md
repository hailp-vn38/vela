# ADR 0169 — LLM Gateway là một crate và một provider; model ref `<vendor>/<model>`

Status: Accepted, 2026-12-15.
Keeps: [ADR 0130](0130-internal-llm-gateway-oauth-account-pools.md) cho tài khoản OAuth, pool và renewal ngoài luồng; [ADR 0156](0156-gateway-call-owns-refresh-and-failover.md) cho refresh và failover thuộc Gateway Call; [ADR 0160](0160-inference-api.md) cho Inference API.
Supersedes: adapter `llm_gateway` và provider ref `pool:<vendor>` / `account:<key>` của provider trong `vela-server`. Thuật ngữ Pool Model trong ADR 0160 đổi thành Gateway Model.

## Context

LLM Gateway nằm trong `vela-server` ở hai nơi: `services/llm_gateway` (tài khoản, lease, OAuth, wire HTTP) và `providers/llm/gateway` (adapter `llm_gateway`, provider `openai` có `gateway_binding`, Muse). Một model có hai nguồn cấu hình: dòng `providers` mang binding, và Pool Model ghi vào cùng bảng `providers`. Inference API và các nơi chọn LLM gọi cùng một model bằng hai tên khác nhau tùy đường đi. Mọi thay đổi ở wire HTTP cũng buộc biên dịch lại cả `vela-server`.

## Decision

1. Gateway là crate `crates/llm-gateway` (package `llm_gateway`). Crate chỉ phụ thuộc `llm-types`, `secrets`, `browser` và crate ngoài, không biết `vela-server`. Crate sở hữu tài khoản, lease, OAuth, wire HTTP, `ModelRef`, bảng `llm_gateway_models` (repo và catalog) và facade `Gateway::open_chat`, `vision`.
2. `vela-server` có đúng một provider của gateway: `GatewayLlmProvider`, dựng cho mỗi ref `gateway:<model ref>`. Model `mu/*` đi vào Muse; vendor khác đi qua facade. Adapter `llm_gateway` và `gateway_binding` bị gỡ.
3. Model ref có dạng `<vendor>/<model>[@<account_key>]`. Mã vendor ngắn:

   | Mã | Vendor (`GatewayVendor`) | Tên dài chấp nhận khi parse |
   | --- | --- | --- |
   | `cc` | Anthropic | `anthropic` |
   | `cx` | OpenaiCodex | `openai_codex` |
   | `gm` | Gemini | `gemini` |
   | `gh` | GithubCopilot | `github_copilot` |
   | `mu` | Muse | `muse` |

   Dạng chuẩn luôn là mã ngắn, và tên model giữ nguyên hoa thường. Không có `@` thì gọi qua pool của vendor. Có `@` thì ghim tài khoản; vendor của tài khoản phải trùng vendor trong ref, nếu không thì từ chối trước khi gọi upstream.
4. Provider ref trong `vela-server` là `gateway:<model ref>`. Mọi nơi lưu LLM ref (cài đặt agent, template, tin tức, knowledge, cài đặt nền) dùng chuỗi này. Model chưa có trong `llm_gateway_models`, hoặc đang tắt, bị từ chối trước khi gọi upstream.
5. Inference API nhận model ref dạng chuẩn; tên dài và alias vẫn gọi đúng model. Bảng `inference_api_aliases` trỏ tới `model_ref` (UNIQUE, khóa ngoại tới `llm_gateway_models`), không còn `provider_id`.
6. Dữ liệu cũ được migrate khi khởi động, bằng Rust, sau khi sqlx đã chạy. Bước này chuyển các dòng `providers` và ref sang model ref, rồi trong cùng một transaction: dựng lại `inference_api_aliases` với `model_ref NOT NULL`, sau đó mới xóa các dòng đã chuyển. Không dùng SQL vì sqlx chạy trước khi `model_ref` được điền, nên một bảng dựng lại bằng SQL sẽ làm hỏng alias của DB cũ. Khi còn alias chưa có `model_ref`, cả hai bước chờ, và dòng cũ được giữ lại.
7. File config còn instance `llm_gateway`, hoặc `openai` có `gateway_binding`, làm dừng khởi động. Lỗi nêu tên instance và yêu cầu chuyển model vào `llm_gateway_models`.
8. Muse được tách làm hai phần. Phần credential và đăng nhập (`crates/llm-gateway/src/vendors/muse`: cấu hình, bootstrap phiên trình duyệt, credential) đã nằm trong crate. Phần provider (`MuseProvider`, workflow, noise, proto) vẫn ở `vela-server`, tại `providers/llm/muse`, vì các trait `AgentTaskProvider` và `DurableMediaProvider` còn ở `vela-server` và crate không được phụ thuộc ngược lên đó. Phần provider chuyển sau khi hai trait này xuống crate.

## Consequences

- Sửa wire hoặc lease chỉ biên dịch lại `llm-gateway` và các crate phía trên. Số đo nằm trong [đánh giá tách crate](../vela-server-build-split-assessment.md), mục "Cách đo lại".
- Mỗi ref có một nguồn cấu hình là `llm_gateway_models`. Model thêm hoặc sửa khi đang chạy có hiệu lực ở catalog agent, Inference API, runtime nền và knowledge: runtime `gateway:` được dựng từ dòng ở lần dùng đầu tiên qua `ProviderRuntimeManager`, nên không cần khởi động lại. Model tắt bị từ chối ở mỗi lời gọi (G5), kể cả khi runtime đã dựng trước đó.
- Xóa model đang có alias Inference API bị từ chối (409), để alias không mất lặng lẽ. Chỉ lần nhập backup kiểu `replace` mới xóa theo cascade.
- Một dòng cũ không chuyển được (ví dụ tài khoản đã mất) được ghi log và giữ nguyên trong bảng, nhưng sau khi adapter bị gỡ thì không còn gọi được. File config có instance cũ phải được chuyển bằng tay trước khi khởi động.
- Backup chứa `llm_gateway_models`. Nhập một backup cũ sẽ chạy lại migration.
- Chi tiết kỹ thuật nằm trong `.scratch/llm-gateway-crate/spec.md`.
