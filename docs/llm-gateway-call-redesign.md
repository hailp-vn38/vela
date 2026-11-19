# Thiết kế lại luồng gọi LLM Gateway

Status: proposed, 2026-11-18.
ADR: [ADR-0156](adr/0156-gateway-call-owns-refresh-and-failover.md) (Proposed, sửa một phần ADR-0130).
Spec và ticket: [.scratch/llm-gateway-call/spec.md](../.scratch/llm-gateway-call/spec.md).
Thuật ngữ: `GLOSSARY.md` mục *Internal LLM Gateway & OAuth Accounts* (Gateway Lease, Gateway Call, Gateway Attempt, Committed Attempt, Account Health).

## 1. Vấn đề

Luồng hiện tại của `LlmGatewayProvider`:

```
LlmProvider::stream / execute_operation
 └─ open_chat_stream_with_config            provider/chat.rs
     ├─ hub.acquire_lease(binding)
     ├─ vendor == Muse → spawn_muse_chat_stream   (vòng lặp riêng)
     └─ for attempt in 0..MAX_POOL_FAILOVER_ATTEMPTS
          ├─ resolve_endpoint_for
          ├─ dispatch_chat_wire → match vendor → wire_xxx::open_sse_stream
          ├─ Unauthorized → hub.try_refresh_on_unauthorized → gọi lại 1 lần
          ├─ finalize_wire_result → hub.report_outcome
          └─ pool → hub.acquire_lease lại
```

Interface của `LlmGatewayHub` mà caller phải học gồm `acquire_lease`, `try_refresh_on_unauthorized(rejected_token)`, `report_outcome`, `acquire_account_for_polling` và `health_probe`, cùng một **thứ tự bắt buộc** giữa chúng. Vì giao thức này lộ ra ngoài, mỗi caller tự viết lại vòng lặp:

| Bản chép | Khác biệt so với chat |
|---|---|
| `provider/chat.rs` | bản tham chiếu |
| `provider/vision.rs` | mọi lỗi `acquire_lease` thành `Rejected`; hết lượt failover cũng trả `Rejected`, mất `RateLimited`/`Unauthorized` |
| `provider/muse_ops.rs::spawn_muse_chat_stream` | failover không kiểm tra account mới khác account cũ |
| `provider/muse_ops.rs::execute_muse_with_auth_refresh_and_failover` | như trên |
| `provider/muse_task.rs` | không refresh, không failover; lỗi lease đều thành `Rejected` |

Các vấn đề khác:

- **Chọn wire bằng `match lease.vendor`** lặp ở chat và vision, có nhánh `Muse => unreachable!()`. Signature giữa các wire lệch nhau. Cách phân loại HTTP status vừa nằm trong `check_wire_status` dùng chung, vừa bị Gemini và Codex viết lại.
- **Nhận diện Muse bị rải rác**: các check `Pool(Muse) || model.starts_with("muse-")` lặp ở `default_tags_for_config`, `agent_task`, `durable_media`, `supports_tools` và `execute_operation`. `supports_tools` trả `true` cho binding `account:<key>` của một account Muse, trong khi `agent_task` nhận ra account đó là Muse.
- **`last_error_detail`** là slot dùng chung trên một provider được chia sẻ qua `Arc`, bị xoá ở đầu mỗi lần gọi. Hai lần gọi song song có thể đọc nhầm chi tiết lỗi của nhau. `services/task_flow/agent_settings/gateway_executor.rs` đọc slot này sau mỗi lần gọi.
- **`SharedGatewayHub::global()`** là service locator. Hub mặc định không có DB. `app/mod.rs` gọi `set_global` sau khi `apply_load_plan_with_metering` đã chạy, nên tính đúng đắn phụ thuộc vào việc provider gateway được build lười, sau thời điểm đó. Ràng buộc này không được ghi ở đâu. Muse pool (`muse/pool/connect.rs`, `muse/pool/job_sessions.rs`) và `task_flow` cũng tự lấy global.
- **Trạng thái runtime nằm chung với bản ghi DB**: `reload_snapshot` phải tự chép cooldown cũ sang snapshot mới. `report_outcome(Unauthorized)` chỉ ghi trong RAM, nên bị lần reload sau ghi đè bằng `status` trong DB, làm một account vừa bị 401 trở lại `Active`.
- **Hub gộp control plane và data plane**: OAuth login, CRUD account/pool, quota, proactive refresh và lease cùng nằm trên một struct. Provider chỉ cần phần data plane.

## 2. Bố cục đích

```
services::llm_gateway
├─ leases/        DATA PLANE — provider chỉ phụ thuộc vào đây
│   ├─ GatewayLeases { run, run_pinned, probe, pin, vendor_of }
│   ├─ records    bản ghi Gateway Account đọc từ DB, chỉ thay nguyên khối
│   ├─ health     Account Health (cooldown, cần xác thực lại), chỉ data plane ghi
│   └─ select     hàm thuần chọn account
├─ admin/         CONTROL PLANE — CRUD, OAuth Login Session, quota, proactive refresh
└─ vendors/       OAuthVendorDriver (giữ nguyên)

providers::llm::gateway
├─ wire/          trait WireAdapter + anthropic, codex, gemini, copilot
├─ http.rs        GatewayHttpProvider: LlmProvider
├─ muse/          MuseProvider: LlmProvider + AgentTaskProvider + DurableMediaProvider
└─ factory.rs     xác định vendor một lần lúc build, rồi dựng provider tương ứng
```

## 3. Gateway Call: `GatewayLeases::run`

```rust
pub enum FailureKind {
    RateLimited { retry_after_secs: Option<u64> },
    Unauthorized,
    Transient,   // 5xx, lỗi transport
    Rejected,    // 4xx khác
    Fatal,       // không được thử lại kể cả trong pool
}

pub struct AttemptFailure {
    pub kind: FailureKind,
    pub committed: bool,           // Committed Attempt: cấm refresh và failover
    pub detail: Option<String>,
}

pub enum NoLease { CoolingDown, NeedsReauth, Unavailable }

pub struct GatewayCallError {
    pub kind: GatewayCallErrorKind,   // NoLease(NoLease) | Attempt(FailureKind)
    pub account_key: Option<String>,
    pub detail: Option<String>,
}

impl GatewayLeases {
    pub async fn run<T, F, Fut>(&self, binding: &GatewayBinding, attempt: F)
        -> Result<GatewayCallOk<T>, GatewayCallError>
    where F: FnMut(GatewayLease) -> Fut,
          Fut: Future<Output = Result<T, AttemptFailure>>;

    pub fn probe(&self, binding: &GatewayBinding) -> Result<(), NoLease>;
    pub fn pin(&self, account_key: &str) -> Result<GatewayLease, NoLease>;
    /// Like `run` for a durable session already bound to `account_key`: skips quota cooldown,
    /// still refuses disabled or reauth-required accounts, never fails over.
    pub async fn run_pinned<T, F, Fut>(&self, account_key: &str, attempt: F) -> Result<GatewayCallOk<T>, GatewayCallError>;
    pub fn vendor_of(&self, binding: &GatewayBinding) -> Option<GatewayVendor>;
}
// GatewayCallOk<T> { value: T, account_key: String } — caller cần account_key để ghim Job Session.
```

Thuật toán của `run`, nằm ở đúng một nơi:

1. Lấy lease theo binding. Không có lease thì trả `NoLease`, phân loại như `acquire_lease` hiện tại.
2. Gọi `attempt(lease)`.
3. Nếu `Unauthorized`, chưa commit và account chưa refresh trong Gateway Call này: refresh single-flight với token bị từ chối, rồi gọi lại đúng một lần trên cùng account.
4. Báo kết quả cho Account Health: thành công, `RateLimited` (cooldown), hoặc `Unauthorized` sau khi refresh không cứu được.
5. Với binding `pool:<vendor>`, chưa commit, `kind` thuộc {`RateLimited`, `Unauthorized`, `Transient`, `Rejected`} và còn lượt: lấy lease mới **khác account vừa thử**. Không có account khác thì dừng.
6. Khi dừng, trả lỗi đã phân loại của Gateway Attempt cuối cùng, không đổi thành `Rejected`.

Giới hạn số lượt vẫn là `MAX_POOL_FAILOVER_ATTEMPTS = 4` cho pool và 1 cho account. Refresh không tính là một lượt mới.

**Commit theo từng loại caller:**

- HTTP wire: `open_sse_stream` chỉ trả `Ok(stream)` sau khi status đã được kiểm tra, nên mọi lỗi trả về từ `attempt` đều chưa commit. Lỗi giữa stream đi theo terminal path (ADR-0023).
- Muse chat stream: `run` chạy bên trong task đã spawn; `committed = emitted_delta`.
- Muse media và vision: `committed = started_running`.

Map sang `LlmError` diễn ra ở đúng một hàm `GatewayCallError::into_llm_error`, giữ bảng map hiện có của `WireError::into_llm_error`.

## 4. WireAdapter

```rust
pub(crate) struct WireCtx<'a> {
    pub http: &'a reqwest::Client,
    pub endpoint: &'a str,
    pub lease: &'a GatewayLease,
    pub cfg: &'a LlmGatewayConfig,
}

#[async_trait]
pub(crate) trait WireAdapter: Send + Sync {
    fn vendor(&self) -> GatewayVendor;
    async fn open_chat(&self, ctx: &WireCtx<'_>, req: &LlmRequest)
        -> Result<LlmEventStream, AttemptFailure>;
    async fn vision(&self, ctx: &WireCtx<'_>, prompt: &str, image: &[u8], mime: &str)
        -> Result<LlmOutput, AttemptFailure>;
}
```

- Mỗi adapter tự phân loại status, mặc định dùng helper chung (giữ nguyên ngữ nghĩa của `check_wire_status`). Gemini giữ cách xử lý 403 riêng, Codex giữ `check_codex_response_status`.
- Chi tiết lỗi đi trong `AttemptFailure.detail`. Không adapter nào nhận `ErrorDetailSlot`.
- Có 4 adapter, nên đây là seam thật.

## 5. Hai provider thay cho một

Factory hỏi `GatewayLeases::vendor_of(binding)` một lần:

- `Muse` → `MuseProvider`: luôn có tag Chat/Vision/Image/Video, `supports_tools = false`, có `agent_task` và `durable_media`, giữ quy tắc "text rỗng thì `Rejected`".
- Vendor khác → `GatewayHttpProvider { leases, adapter: Arc<dyn WireAdapter> }`.

Mọi nhánh `starts_with("muse-")` đều bị xoá. Riêng `from_openai_config` (adapter `"openai"` có `gateway_binding`) vẫn dựng `GatewayHttpProvider` với `adapter_name = "openai"`.

Binding `account:<key>` mà lúc build chưa biết vendor (lúc boot, provider được build trước khi hub nạp snapshot) dùng `LateBoundGatewayProvider`. Mỗi lời gọi và mỗi câu hỏi capability, nó đọc `vendor_of` trong RAM; lần đầu biết vendor, nó dựng provider thật một lần rồi uỷ quyền. Khi chưa biết vendor, lời gọi trả `Rejected` như `AccountNotFound` hiện nay, và tag lấy từ config. Trả lỗi build bị loại, vì lỗi build provider bắt buộc chặn server khởi động. Chi tiết ở Q1 của spec.

## 6. Account Health tách khỏi records

- `records`: `Arc<GatewayRecords>`, bản ghi đọc từ DB và đã giải mã. Admin thay nguyên khối qua `reload`.
- `health`: map `account_key → AccountHealth { cooldown_until, observed_unauthorized: Option<CredentialFingerprint> }`.
- `select(records, health, quotas, cursor, now)` là hàm thuần, được `run`, `probe` và `pin` dùng chung. Logic phân loại `NoLease` hiện đang chép giữa `health_probe` và `acquire_lease` gom về đây.
- **Reload không xoá Account Health.** Trạng thái "đã thấy 401" chỉ hết khi credential của account thay đổi (fingerprint khác), khi refresh thành công, hoặc khi Admin thao tác (bật lại account, `clear_cooldown`, import lại cookie).

## 7. Tách data plane và control plane, bỏ global

- `LlmGatewayHub` (control plane) giữ `Arc<GatewayLeases>`, ghi records qua `GatewayLeases::replace_records` và gọi refresh qua cùng khoá single-flight.
- `ProviderBuildContext { gateway: Arc<GatewayLeases>, … }` được truyền vào `LlmFactory::build`. Có 4 impl `LlmFactory` cần đổi signature.
- Xoá `SharedGatewayHub`. Muse pool nhận một handle để lưu credential mới phát hiện (`persist_muse_runtime_credential`), thay vì tự lấy global.

## 8. Endpoint

Các heuristic URL legacy trong `resolve_endpoint_for` (URL OpenAI/Gemini cũ, URL mặc định của vendor khác) được chuẩn hoá một lần lúc load config. Lúc chạy, endpoint chỉ còn là `cfg.base_url.unwrap_or(vendor.default_base_url())`.

## 9. Test

| Tầng | Test qua interface | Cần gì |
|---|---|---|
| `GatewayLeases::run` | refresh 401, failover, commit, giữ loại lỗi, chỉ đổi sang account khác | closure giả, hub không DB |
| `select` | round-robin, quota, phân loại `NoLease`, health qua reload | dữ liệu thuần, `Instant` do test truyền vào |
| `WireAdapter` | parse SSE, phân loại status | fixture SSE, `TcpListener` |
| Provider | vài kịch bản end-to-end hiện có | giữ lại test trong `providers/llm/gateway/tests.rs` |

Sau khi có test ở tầng `run`, các test retry trùng lặp ở tầng provider bị xoá (replace, don't layer).

## 10. Thay đổi hành vi có chủ đích

1. Vision giữ loại lỗi (`RateLimited`, `Unauthorized`, cooldown, reauth) thay vì luôn `Rejected`.
2. Muse failover chỉ đổi sang account khác.
3. Lỗi lease trong `muse_task` map nhất quán: `NeedsReauth` → `AgentTaskError::NeedsReauth`, `CoolingDown` → `RetryLater`, còn lại → `Rejected`.
4. Account đã bị 401 vẫn ở trạng thái cần xác thực lại qua reload, cho tới khi credential đổi hoặc Admin thao tác.
5. `supports_tools` của binding `account:<key>` trỏ tới account Muse trả `false`.

Mọi thứ khác giữ nguyên hành vi, bao gồm giới hạn lượt, cooldown 15–600 s, single-flight refresh và wire format.
