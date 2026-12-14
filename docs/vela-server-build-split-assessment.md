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
2. Tách `browser/` thành crate `browser`. Rủi ro thấp, dùng làm mẫu.
3. Cắt các vòng phụ thuộc của `providers`:
   - Chuyển `LlmCapabilityTag` cùng các hàm tag/identity mà `config` cần xuống `config`, hoặc xuống một crate kiểu dữ liệu chung.
   - Cho `database` gọi validate qua trait/registry do tầng trên tiêm vào, thay vì gọi thẳng `providers::*`.
   - Chuyển `ResidentRuntime` từ `workers` sang `providers`, hoặc đổi chiều phụ thuộc.
   - Quyết định chỗ đặt `llm_gateway` so với `providers/llm`.
4. Tách `providers` (hoặc tách riêng `providers-llm` / `providers-tts`).
5. Đo lại bằng các kịch bản ở mục 1 sau mỗi bước, giữ lại số liệu để so sánh.

## Cách đo lại

```bash
scripts/agent-test.sh run -- cargo build -p vela-server --timings
touch crates/vela-server/src/browser/mod.rs && time scripts/agent-test.sh run -- cargo check -p vela-server
touch crates/vela-server/src/browser/mod.rs && time scripts/agent-test.sh run -- cargo build -p vela-server
```

Báo cáo timings nằm trong `~/.cache/ai-agent-voice-target/cargo-timings/`.
