# Đánh giá tách crate `vela-server` để tăng tốc build

Đo ngày 2026-12-14 trên máy dev (macOS), profile `dev` (`debug = "line-tables-only"`).

## 1. Thời gian build

| Kịch bản | Thời gian |
|---|---|
| Build `vela-server` khi deps đã có sẵn (lib chạy lại toàn bộ) | lib **58,3s** + 4 bin ~4s mỗi bin (chạy song song), tổng ~66s |
| `touch` 1 file, chạy `cargo check` | **7–9s** |
| `touch` 1 file, chạy `cargo build` | **~17s** (lib 12,2s + link lại 4 bin ~4s mỗi bin) |

Nhận xét:

- Toàn bộ thời gian nằm ở chính crate `vela-server`. Ở lần build lại, 705 unit phụ thuộc đều mất ~0s, nên deps không phải vấn đề.
- Sửa một dòng mất ~7–9s cho `check` và ~17s cho `build`. Khoảng 4s trong đó là link lại 4 binary: `vela-server`, `provider-bench`, `provider-runtime-bench`, `zerotts-core-check`.
- Khi lặp code, dùng `cargo check`, hoặc `cargo build --bin vela-server` để không link 3 bin bench/check.

### Đo lại sau khi gỡ adapter `llm_gateway` (2026-12-15, ADR 0169)

Đo trên cây cuối của nhánh `feat/llm-gateway-ticket-09`, cùng máy và cùng profile `dev`, theo mục "Cách đo lại" (file đo là `crates/vela-server/src/config/validation.rs`).

| Kịch bản | Thời gian (real) |
|---|---|
| `touch` `crates/vela-server/src/config/validation.rs`, `cargo check -p vela-server` | **10,31 s** |
| `touch` `crates/vela-server/src/config/validation.rs`, `cargo build -p vela-server` | **17,62 s** |
| `touch` `crates/llm-gateway/src/wire/openai.rs`, `cargo check -p vela-server` | **10,37 s** |
| `touch` `crates/llm-gateway/src/wire/openai.rs`, `cargo build -p vela-server` | **14,65 s** |

Nhận xét:

- Sửa một file trong `vela-server` vẫn biên dịch lại cả lib của `vela-server`. Tách crate chưa làm giảm chi phí này, vì `vela-server` vẫn là một crate lớn.
- Sửa wire của `llm-gateway` cũng chạy `check` của `vela-server` ở mức ~10 s, vì crate phụ thuộc phải được kiểm lại. Khác biệt có ở `build` (14,65 s so với 17,62 s), nhưng số đo chỉ có một lần chạy, không đủ để kết luận.
- Số "7–9 s check, ~17 s build" ở trên được đo khi `browser` còn nằm trong `vela-server`. Số mới không so trực tiếp được với số cũ, vì vậy đây là mốc đo lại chứ không phải bằng chứng về tốc độ.
- Lợi ích thực của tách crate, theo kết quả trên, là chưa đủ để tăng tốc vòng lặp sửa `vela-server`. Bước tiếp theo nếu cần tăng tốc là tách `providers` (mục 6, bước 5).

## 2. Kích thước module (dòng code `src/`, tổng ~238k, trong đó ~34k là tests)

| Module | Dòng | Module con lớn |
|---|---|---|
| `services/` | 71k | `task_flow` 33k, `llm_gateway` 10k, `provider` 8k, `memory` 5k |
| `providers/` | 55k | `llm` 27k, `tts` 17,5k, `asr` 2,6k |
| `app/` | 38k | |
| `database/` | 19k | |
| `session/` | 17k | |
| `tools/` | 10k | |
| `workers/` | 8,5k | |
| `browser/` | 6k | |
| `config/` | 4,5k | |
| `protocol/` | 0,9k | |

## 3. Tần suất sửa (số commit trong 90 ngày, tổng 322 commit chạm `vela-server`)

| Module | Commit |
|---|---|
| `app` | 125 |
| `services/task_flow` | 52 |
| `providers/llm` | 50 |
| `session` | 47 |
| `services/provider` | 42 |
| `config` | 39 |
| `database` | 34 |
| `workers` | 32 |
| `tools` | 29 |
| `providers/tts` | 21 |
| `services/llm_gateway` | 16 |
| `browser` | 15 |

## 4. Ma trận phụ thuộc (số lần tham chiếu `crate::<to>` trong module `<from>`)

```
from\to   app servi provi datab sessi tools worke brows confi audio proto
app         -   193    99   141    44    33     8     1    10     5     6
services   10     -   222   108     7     9    25     6    48    11     1
providers   1    51     -    62     0     0    11     7    46    10     0
database    1     5    15     -     1     4     0     0    12     1     0
session     0    92    78    31     -    48    21     0    30    24    13
tools       5     9     2    18     0     -     0     0    12     0     0
workers     0     1    29     0     0     0     -     0     0     2     0
browser     0     0     0     0     0     0     0     -     9     0     0
config      1     1    19     2     0     1     0     0     -     0     0
audio       0     0     1     0     0     0     0     0     0     -     0
protocol    0     1     0     0     0     1     0     0     0     0     -
```

Các vòng phụ thuộc quanh `providers`. Cần cắt các vòng này trước khi tách được thành crate:

| Vòng | Chiều xuôi | Chiều ngược |
|---|---|---|
| providers ↔ config | providers dùng `TtsInstanceConfig`, `RuntimeConfig`, `defaults`, `SecretString` (46) | config dùng `llm::LlmCapabilityTag`, `effective_capability_tags`, `local_model_identity` (19) |
| providers ↔ database | providers dùng `database::provider_config` (47), `secrets` (9) | database dùng `ProviderRef::parse`, `validate_config` của các adapter, `compiled_provider_adapter_registry` (15) |
| providers ↔ services | providers dùng `services::llm_gateway` (41) | services dùng providers 222 lần |
| providers ↔ workers | providers dùng `workers::ResidentRuntime` (9) | workers dùng `TtsWorker`, `TtsError` (29) |

## 5. Đánh giá các ứng viên tách

| Ứng viên | Kích thước | Tần suất sửa | Độ khó tách | Kết luận |
|---|---|---|---|---|
| `browser/` | 6k | thấp (15) | **dễ**, chỉ phụ thuộc `config` (9) | Tách đầu tiên để chạy thử quy trình. Lợi ích về tốc độ nhỏ |
| `providers/` | 55k | cao (`llm` 50) | **khó**, vướng 4 vòng phụ thuộc ở trên | Đáng tách nhất về kích thước, nhưng phải cắt các vòng trước |
| `services/llm_gateway/` | 10k | thấp (16) | trung bình: dùng `database::llm_gateway` (20) và `providers::llm` (8). `providers` lại gọi ngược vào nó (41) | Nên tách **cùng lúc** với `providers/llm`, hoặc tách trước để `providers` phụ thuộc vào nó |
| `protocol/` | 0,9k | thấp | dễ | **Không đáng tách**: quá nhỏ, không giảm được thời gian build |
| `services/task_flow/` | 33k | cao (52) | chưa đo | Lớn nhất và nằm "trên cùng". Tách ra thì sửa `app`/`session` không phải biên dịch lại nó, nhưng sửa chính nó thì vẫn phải biên dịch lại |

### Lưu ý về lợi ích

Tách crate chỉ rút ngắn thời gian khi **file hay sửa nằm ở crate nhỏ và nằm dưới cùng**. Module được sửa nhiều nhất là `app` (125 commit), và nó luôn nằm trong crate gốc. Vì vậy:

- Sửa trong `app` sẽ nhanh hơn chỉ khi crate gốc nhỏ đi, tức là phải chuyển ra ngoài được phần lớn của `providers` và `services`.
- Sửa trong `providers/llm` sau khi tách thì phải biên dịch lại cả crate providers **và** crate gốc. Lợi ích chỉ đến từ việc mỗi crate nhỏ hơn, cộng với việc các crate độc lập được biên dịch song song.

## 6. Thứ tự đề xuất

1. **Ngay, không cần tách**: dùng `cargo check` khi lặp, và chỉ build `--bin vela-server`. Thử linker nhanh hơn (`lld`) để giảm phần link ~4s.
2. ~~Tách `browser/` thành crate `browser`.~~ **Đã xong** (crate `crates/browser`).
3. Cắt các vòng phụ thuộc của `providers`:
   - ~~Chuyển `LlmCapabilityTag` cùng các hàm tag xuống một crate kiểu dữ liệu chung.~~ **Đã xong**: crate `crates/llm-types`. `config` vẫn re-export các struct config của providers (`OpenAiConfig`, `LlmGatewayConfig`, …), nên vòng `providers ↔ config` mới cắt được phần tag.
   - Cho `database` gọi validate qua trait/registry do tầng trên tiêm vào, thay vì gọi thẳng `providers::*`.
   - Chuyển `ResidentRuntime` từ `workers` sang `providers`, hoặc đổi chiều phụ thuộc.
   - ~~Đặt `llm_gateway` dưới `providers/llm` và cắt 4 chỗ phụ thuộc ngược.~~ **Đã xong** (mục 7.2).
4. ~~Tách crate `llm-gateway` (mục 7.1).~~ **Đã xong** (ADR 0169): crate `crates/llm-gateway`; adapter `llm_gateway` và `gateway_binding` đã gỡ, `providers/llm/gateway` đổi tên thành `providers/llm/muse`.
5. Tách `providers` (hoặc tách riêng `providers-llm` / `providers-tts`).
6. Đo lại bằng các kịch bản ở mục 1 sau mỗi bước, giữ lại số liệu để so sánh.

## 7. Chỗ đặt LLM Gateway sau khi tách

Kết luận: gateway đã tách thành crate `crates/llm-gateway` (ADR 0169). Trong `vela-server` còn lại `providers/gateway_llm.rs` (provider `gateway:<model ref>`) và `providers/llm/muse/` (Muse). Adapter `llm_gateway` và `gateway_binding` đã gỡ; dữ liệu cũ được migrate khi khởi động.

### 7.1. Phân tầng sau khi tách

```
llm-types      kiểu LLM dùng chung: LlmRequest, LlmEvent, LlmError, LlmCapabilityTag…
secrets        SecretRef, SecretValue, SecretResolver, CredentialCipher, SecretString
llm-gateway    tài khoản, lease, OAuth, wire HTTP, ModelRef, llm_gateway_models (repo và catalog), Gateway (open_chat, vision)
vela-server    providers (openai, tts, asr, GatewayLlmProvider, Muse), task_flow, inference_api, app/admin
```

`llm-gateway` chỉ phụ thuộc `llm-types`, `secrets`, `browser` và crate ngoài; `llm-types` và `secrets` không phụ thuộc crate nào của workspace. Đây là ràng buộc G3 của spec. Test `g3_manifests_depend_only_on_allowed_workspace_crates` đọc mọi bảng dependency (cả dev và target) của ba manifest và từ chối bất kỳ crate workspace nào ngoài danh sách cho phép.

### 7.2. Các chỗ phụ thuộc ngược đã cắt (2026-12-14)

| # | Chỗ rò trước đây | Đã làm |
|---|---|---|
| a | `GatewayCallError::into_llm_error` trong `leases` dùng `providers::llm::LlmError` | Thay bằng `impl From<GatewayCallError> for LlmError` trong `providers/llm/gateway/provider/mod.rs`. Gateway không còn biết `LlmError` |
| b | `MAX_POOL_FAILOVER_ATTEMPTS` khai báo ở providers, được `leases` dùng | Chuyển vào `services/llm_gateway/leases/mod.rs`, cạnh `run` |
| c | `hub/pools.rs` dựng `LlmGatewayConfig`, gọi `valid_llm_tags`/`llm_config_tags`, ghi `provider_config` và audit | Chuyển thành module `services/pool_models` (`PoolModels::new(&hub, pool)`), nằm trên cả hub lẫn providers. Các tag dùng chung chuyển sang crate `llm-types` |
| d | Phần credential của Muse nằm trong providers nhưng driver ở gateway dùng | `config.rs`, `credentials/`, `browser_bootstrap` chuyển sang `services/llm_gateway/vendors/muse/`. Providers giữ `client`, `noise`, `proto`, `pool`, `workflow` |

Bảng này ghi lại các chỗ đã cắt trước khi tách crate; các phần còn lại được xử lý theo ADR 0169.

### 7.3. Đã làm khi gỡ adapter (ADR 0169)

- `services/llm_gateway` là crate `crates/llm-gateway`; không còn re-export `services::llm_gateway`.
- `providers/llm/gateway` đổi tên thành `providers/llm/muse`. Phần còn lại của module gateway (HTTP adapter, `GatewayHttpProvider`, `LateBoundGatewayProvider`, `LlmGatewayProvider`, `LlmGatewayConfig`, descriptor) đã xóa.
- `GatewayModelConfig` (`providers/gateway_model_config.rs`) thay `LlmGatewayConfig` cho provider `gateway:`. Trường `gateway_binding` thành `binding`. Đã bỏ `cdp_port` và `headless` (không ai đọc). `base_url` chỉ còn là seam cho test: trường này `#[serde(skip)]`, nên không đọc và không ghi vào config lưu trữ.
- `TimeoutProfile`, `CustomLimits`, `resolve`, `valid_timeout_bounds` chuyển sang `providers/llm/timeout.rs`, vì `openai` cũng dùng.
- Migration đọc hàng cũ bằng bản sao đóng băng trong `database/llm_gateway_migration/legacy_row.rs`.

### 7.4. Hành vi của migration sau vòng review (2026-12-15)

- Một lần chạy đổi ref ở DB và ở ba nơi ngoài DB (`agent_settings.json`, `orchestrator.db`, news settings), rồi mới xoá các dòng `providers` đã chuyển. Nếu một file ngoài DB tồn tại mà không đọc, parse hoặc ghi được, lần chạy đặt `retire_deferred` và **giữ nguyên các dòng cũ**. Lần chạy sau còn ánh xạ `llm_<key>` để đổi nốt ref, rồi mới xoá.
- Khi nhiều dòng cùng model ref, dòng đang bật thắng dòng đã tắt; giữa các dòng cùng trạng thái, id nhỏ nhất thắng.
- `max_total_ms` của một dòng không đặt profile được so với profile mặc định của vendor (Muse là Agentic 1800 s, các vendor khác Standard 600 s), qua `vendor_default_timeout_profile`. Hàm này cũng là mặc định của runtime, nên migration không rút ngắn timeout.
- Sau khi nhập backup, migration chạy lại. Nếu lỗi, báo cáo import có một cảnh báo và lần khởi động sau chạy lại.
- Ref `config:llm:<key>` không còn được migrate: khởi động từ chối config cũ trước khi migration chạy (D23, ticket 09).

### 7.5. Bố cục module sau vòng review

- `llm-gateway`: `catalog/` (`model.rs`, `models.rs`, `validate.rs`, `view.rs`), `gateway/` (`facade.rs`, `call.rs`, `chat.rs`, `vision.rs`, `options.rs`) và `vendors/fake.rs` (driver giả cho test) đều để `mod.rs` chỉ khai báo và re-export. Test nằm ở `tests/mod.rs` cùng `tests/fixtures.rs`.
- `vela-server/app`: `gateway_wiring.rs` (hub, pin source, chạy migration khi khởi động và sau import) và `backup_import.rs` (companion settings của backup). Nhờ đó `startup.rs` còn 973 dòng (trước 997) và `state.rs` 1344 dòng (trước 1424).
- `vela-server/database/llm_gateway_migration`: `run.rs` (một lần chạy) và `report.rs` (kiểu báo cáo).
- Ref `gateway:<model ref>` được đọc ở một chỗ: `GATEWAY_PREFIX`, `gateway_model_key` và `parse_gateway_key` trong `providers/gateway_model.rs`. Phần `@account` đi qua `ModelRef::model_key`.
- `services/provider/runtime/registry.rs` đã tách thành `registry/` (`acquire`, `admit`, `build`, `complete`, `construct`, `drain`, `inspect`, `state`, và `mod.rs` 66 dòng); file lớn nhất là 296 dòng. `acquire_gateway_until` nằm trong `registry/acquire.rs`.

## Cách đo lại

```bash
scripts/agent-test.sh run -- cargo build -p vela-server --timings
touch crates/vela-server/src/config/validation.rs && time scripts/agent-test.sh run -- cargo check -p vela-server
touch crates/vela-server/src/config/validation.rs && time scripts/agent-test.sh run -- cargo build -p vela-server
touch crates/llm-gateway/src/wire/openai.rs && time scripts/agent-test.sh run -- cargo check -p vela-server
```

Báo cáo timings nằm trong `~/.cache/ai-agent-voice-target/cargo-timings/`.
