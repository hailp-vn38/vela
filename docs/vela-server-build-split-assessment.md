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
4. Tách crate `llm-gateway` (mục 7.5).
5. Tách `providers` (hoặc tách riêng `providers-llm` / `providers-tts`).
6. Đo lại bằng các kịch bản ở mục 1 sau mỗi bước, giữ lại số liệu để so sánh.

## 7. Chỗ đặt `llm_gateway` so với `providers/llm`

Kết luận: **`llm_gateway` nằm dưới, `providers` phụ thuộc vào nó**. Không cần tách cùng lúc. Chiều providers → gateway là chiều đúng. Các chỗ đi theo chiều ngược lại đã được cắt (mục 7.2): hiện `services/llm_gateway` không còn tham chiếu nào tới `crate::providers`.

### 7.1. Hai module khác nhau

- `services/llm_gateway` quản lý tài khoản và credential: OAuth, refresh, quota, account. Nó cũng chứa phần lease nằm trong RAM (`GatewayLeases`).
- `providers/llm/gateway` lo phần wire: `wire_anthropic`, `wire_codex`, `wire_gemini`, `wire_openai`, Muse provider, late-bound provider.

Phía providers chỉ dùng một interface nhỏ: `GatewayLeases::{run, run_pinned, pin, vendor_of, probe}` cùng các kiểu `GatewayBinding`, `GatewayVendor`, `GatewayLease`, `FailureKind`, `AttemptFailure`, `GatewayCallError`. Phía sau `run(binding, attempt)` là việc chọn tài khoản, failover, cooldown, khóa refresh và ghi kết quả. Đây là deep module và là seam cần giữ. Mỗi vendor có 2 adapter ở seam này: driver ở gateway và wire ở providers.

Callback `persist_muse_runtime_credential` được truyền vào qua `ProviderBuildContext` (`providers/factory.rs`), nên providers không tự tạo hub.

Interface rộng của `LlmGatewayHub` (accounts, OAuth, quotas) chỉ phục vụ `app/admin`.

### 7.2. Các chỗ phụ thuộc ngược đã cắt (2026-12-14)

| # | Chỗ rò trước đây | Đã làm |
|---|---|---|
| a | `GatewayCallError::into_llm_error` trong `leases` dùng `providers::llm::LlmError` | Thay bằng `impl From<GatewayCallError> for LlmError` trong `providers/llm/gateway/provider/mod.rs`. Gateway không còn biết `LlmError` |
| b | `MAX_POOL_FAILOVER_ATTEMPTS` khai báo ở providers, được `leases` dùng | Chuyển vào `services/llm_gateway/leases/mod.rs`, cạnh `run` |
| c | `hub/pools.rs` dựng `LlmGatewayConfig`, gọi `valid_llm_tags`/`llm_config_tags`, ghi `provider_config` và audit | Chuyển thành module `services/pool_models` (`PoolModels::new(&hub, pool)`), nằm trên cả hub lẫn providers. Module này chỉ hỏi hub qua `hub.leases().vendor_of()` và `hub.list_vendors()`/`list_accounts()`. Các tag dùng chung chuyển sang crate `llm-types` |
| d | Phần credential của Muse nằm trong providers nhưng driver ở gateway dùng | `config.rs`, `credentials/`, `browser_bootstrap` chuyển sang `services/llm_gateway/vendors/muse/`. `UpstreamFailureKind` định nghĩa ở đó, `providers/.../muse/pool/types.rs` re-export lại. Providers giữ `client`, `noise`, `proto`, `pool`, `workflow` |

`llm_config_tags` vẫn ở `providers::llm` vì nó đọc config JSON của provider và biết về Muse (`pool:muse`, tiền tố `muse-`).

### 7.3. Phân tầng hiện tại và mục tiêu

```
llm-types        LlmCapabilityTag + các hàm tag              (đã là crate)
secrets          SecretRef/SecretValue/SecretResolver, CredentialCipher, SecretString   (đề xuất)
llm-gateway      types, leases, hub, vendors (gồm credential Muse), repo accounts       (đề xuất)
providers        wire adapters, Muse wire, openai, tts, asr…
vela-server      pool_models, app/admin, inference_api, task_flow…
```

### 7.4. Phụ thuộc còn lại của `services/llm_gateway` (đo sau khi cắt)

Không tính tests: ~8,1k dòng. Tests: ~2,5k dòng.

| Phụ thuộc | Số lần | Ghi chú |
|---|---|---|
| `database::llm_gateway::accounts` | 10 | Repo bảng `llm_gateway_accounts` (~165 dòng). Chỉ gateway dùng |
| `database::llm_gateway::pools::list_llm_configs` | 1 | `hub/accounts.rs::load_bound_providers` đọc bảng `providers` để biết provider nào đang bind vào account. Dùng cho view tài khoản và để chặn xoá tài khoản đang được dùng (`AccountInUse`) |
| `database::unix_seconds` | 8 | Hàm nhỏ |
| `database::secrets::{SecretRef, SecretValue, SecretResolver}` | 5 | Trait và kiểu giá trị. Hub đã nhận `Arc<dyn SecretResolver>` từ ngoài |
| `database::credentials::metadata` | 1 | Hàm thuần trên JSON credential |
| `config::SecretString` | 1 | Newtype che giá trị khi `Debug` |
| `database::audit` | 0 | Đã hết sau khi chuyển pool model ra ngoài |
| `database::provider_config` | 0 | Đã hết sau khi chuyển pool model ra ngoài |

Crate ngoài cần có: `browser` (đã là crate), `reqwest`, `sqlx`, `ring`, `sha2`, `url`, `uuid`, `async-trait`, `tokio`, `tokio-util`, `base64`, `serde`, `serde_json`, `thiserror`.

Phía người dùng `llm_gateway`: `providers/llm/gateway` (wire, Muse), `providers/{factory,database_loader}.rs`, `services/{pool_models,inference_api,task_flow,provider/health}`, `app/{state,startup,admin/llm_gateway}`. Tất cả đều nằm trên, đúng chiều.

### 7.5. Đề xuất tách crate `llm-gateway`

Làm theo thứ tự, mỗi bước giữ nguyên hành vi và chạy test trước và sau.

1. **Tạo crate `secrets`** từ phần thuần của `database/security/secrets.rs` và `database/security/credentials.rs`: `SecretRef`, `SecretValue`, `SecretResolveError`, `SecretResolver`, `EnvSecretResolver`, `CredentialCipher`, `credentials::metadata`/`reference`/`valid_input`. Chuyển `SecretString` từ `config/providers.rs` vào đây. `database` và `config` re-export lại để ~70 file đang dùng không phải sửa.
   - Phải giữ lại trong `vela-server`: `adapter_supports_credential`, `provider_secret_env`, `provider_secret_env_for_config`. Các hàm này gọi `providers::compiled_provider_adapter_registry` và `delegates_credentials_to_gateway`, thuộc về vòng `providers ↔ database`.
2. **Xử lý `load_bound_providers`**. Có hai cách:
   - *Đơn giản (đề xuất)*: chuyển truy vấn `list_llm_configs` vào repo của crate `llm-gateway`. Crate chỉ phụ thuộc vào schema bảng `providers`, không phụ thuộc code `vela-server`. Bảng `llm_gateway_accounts` cũng đang phụ thuộc schema như vậy, vì migration nằm ở `vela-server`.
   - *Sạch hơn*: hub nhận một seam `BoundProviderLookup` khi khởi tạo (adapter thật đọc bảng `providers`, adapter giả trong test). Hoặc chuyển phần gắn `bound_providers` vào view và phần chặn xoá lên `PoolModels`, giống cách `list_vendors_detailed` đã làm. Cách này đổi interface `delete_account`, nên chỉ làm khi cần.
3. **Chuyển repo `database/llm_gateway/accounts.rs` vào crate**. `database/llm_gateway/pools.rs` (trừ `list_llm_configs`) đi theo `services/pool_models`, vì nó thao tác trên bảng `providers`.
4. **Chép `unix_seconds`** vào crate, hoặc đặt vào `secrets`/một crate tiện ích nếu crate khác cũng cần.
5. **Chuyển `services/llm_gateway` thành `crates/llm-gateway`**. `vela-server` giữ `pub use llm_gateway as ...` tại `services::llm_gateway` trong giai đoạn chuyển tiếp, để các đường dẫn `crate::services::llm_gateway::*` không phải sửa cùng lúc.
   - Các kiểu view của pool model (`CreatePoolModelRequest`, `UpdatePoolModelPatch`, `GatewayPoolModelView`, `GatewayPoolDetailView`) đang nằm trong `llm_gateway::types`. Chúng chỉ là dữ liệu serde, không tạo vòng. Có thể để nguyên, hoặc chuyển sang `pool_models` nếu tách `models` khỏi `GatewayVendorInfo`.
   - Test của `providers/llm/gateway` đang dùng `FakeOAuthVendorDriver`, `GatewayRecords` (hiện là `pub(crate)`) và `GatewayLeases::replace_records`. Sau khi tách, các phần này cần `pub` sau feature `test-support`, giống crate `browser`.
6. **Đo lại** theo mục 1.

Lợi ích dự kiến: `llm_gateway` ít sửa (16 commit/90 ngày) và nằm dưới `providers/llm` (50 commit). Sau khi tách, sửa wire của provider không biên dịch lại gateway (~8k dòng). Crate gateway chỉ biên dịch lại khi chính nó hoặc `secrets`/`llm-types` thay đổi. Phần `vela-server` nhỏ đi tương ứng.

`services/provider` (runtime, health, diagnostic) dùng `providers` nên nằm phía trên. Phần này chưa phân tích kỹ.

## Cách đo lại

```bash
scripts/agent-test.sh run -- cargo build -p vela-server --timings
touch crates/vela-server/src/browser/mod.rs && time scripts/agent-test.sh run -- cargo check -p vela-server
touch crates/vela-server/src/browser/mod.rs && time scripts/agent-test.sh run -- cargo build -p vela-server
```

Báo cáo timings nằm trong `~/.cache/ai-agent-voice-target/cargo-timings/`.
