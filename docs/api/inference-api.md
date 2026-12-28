# Inference API

Inference API cho phép client bên ngoài (OpenAI SDK, Cursor, LangChain, `curl`) dùng chính các Gateway Model của LLM Gateway (dòng trong `llm_gateway_models`). Server nói wire format OpenAI dưới `/v1`: Chat Completions, Responses (stateless) và Models. `/v1/audio/speech` đọc văn bản bằng TTS provider của server (mục 10).

Quyết định kiến trúc: [ADR 0160](../adr/0160-inference-api.md), [ADR 0174](../adr/0174-inference-api-speech.md).

## 1. Bật Inference API

Cần `api.enabled = true` trong file config (Admin API và Admin Web), rồi bật *Inference API* ở **Hệ thống → Cài đặt hệ thống** và khởi động lại server.

- Mặc định tắt. Biến môi trường `VOICE_INFERENCE_API_ENABLED` không còn tác dụng.
- Khi cờ tắt, `/v1/*` trả 404. Admin API `/api/admin/inference-api/*` vẫn có khi `api.enabled = true`, để Admin chuẩn bị key và alias trước khi bật `/v1`.
- `/v1` không bật CORS. Client gọi từ server-side hoặc CLI, không gọi trực tiếp từ trình duyệt.

## 2. Tạo Inference API Key

Có hai cách, cùng kết quả:

- **Admin Web:** mở trang **Inference API → Keys**, bấm "Tạo key", đặt tên rồi copy secret.
- **Admin API:**

```bash
curl -s -X POST "$BASE/api/admin/inference-api/keys" \
  -H "Authorization: Bearer $ADMIN_WEB_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"name": "laptop-cursor"}'
```

Response 201 có trường `secret` (`vela-sk-...`). **Secret chỉ xuất hiện một lần, trong response này.** Các lần đọc sau chỉ trả `key_prefix`. Mất secret thì thu hồi key và tạo key mới.

Key có toàn quyền gọi mọi model đang lộ ra trên `/v1`. Key không có phạm vi quyền, rate limit hay hạn mức token riêng. Nếu key lộ, thu hồi ngay trên Admin Web (hoặc `DELETE /api/admin/inference-api/keys/{id}`). Request kế tiếp dùng key đó nhận `401 invalid_api_key`.

## 3. Model id và alias

Mỗi Gateway Model đang `enabled` và có tag `chat` được lộ ra với **API Model Id**, là Model Ref dạng chuẩn `<vendor>/<model>` với mã vendor ngắn:

```
cx/gpt-6-luna           ví dụ API Model Id
```

Client có thể gửi tên dài (`openai_codex/gpt-6-luna`); server đưa về cùng dạng chuẩn và gọi cùng một model. Tên có `@<account_key>` trả `404 model_not_found`.

Admin có thể đặt thêm **API Model Alias** cho một Gateway Model (ví dụ `smart`). Quy tắc alias:

- Khớp `[a-z0-9][a-z0-9._-]{0,63}`, không chứa `/`.
- Không được trùng một API Model Id đang có.
- Một Gateway Model có tối đa một alias.
- Xóa Gateway Model đang có alias bị từ chối với `409 gateway_model_aliased`; body liệt kê alias trong `error.aliases`. Xóa alias trước, rồi xóa model.

Đặt alias trên Admin Web (**Inference API → Tổng quan**, cột Models) hoặc gọi API với `{id}` là id số của dòng model (trường `id` trong `GET /api/admin/llm-gateway/models`):

```bash
curl -s -X PUT "$BASE/api/admin/inference-api/models/$MODEL_ID/alias" \
  -H "Authorization: Bearer $ADMIN_WEB_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"alias": "smart"}'
```

### Quy tắc resolve model

Khi client gửi `model`, server thử theo thứ tự:

1. Alias khớp chính xác.
2. Model Ref (dạng chuẩn hoặc tên dài) khớp một Gateway Model đang bật có tag `chat`.

Tên trần (không có vendor, ví dụ `gpt-6-luna`) không được resolve. Không khớp gì thì server trả `404 model_not_found`.

`GET /v1/models` liệt kê mọi API Model Id và alias hiện có. Model đã tắt, đã xoá hoặc mất tag `chat` không xuất hiện. Danh sách có thêm các TTS provider đang bật (mục 10).

## 4. Ví dụ

Admin Web có bản tra cứu tương tác ở **Inference API → API**: từng endpoint, tham số và ví dụ đã điền sẵn base URL và model của server.

Đặt base URL và key:

```bash
export INFERENCE_API_KEY="vela-sk-..."
export INFERENCE_API_BASE="https://your-vela-host/v1"
```

### curl

```bash
# Models
curl -s "$INFERENCE_API_BASE/models" -H "Authorization: Bearer $INFERENCE_API_KEY"

# Chat Completions, không stream
curl -s "$INFERENCE_API_BASE/chat/completions" \
  -H "Authorization: Bearer $INFERENCE_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"model": "smart", "messages": [{"role": "user", "content": "Xin chào"}]}'

# Chat Completions, stream
curl -N -s "$INFERENCE_API_BASE/chat/completions" \
  -H "Authorization: Bearer $INFERENCE_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"model": "smart", "stream": true, "messages": [{"role": "user", "content": "Đếm từ 1 đến 5"}]}'

# Responses, stream
curl -N -s "$INFERENCE_API_BASE/responses" \
  -H "Authorization: Bearer $INFERENCE_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"model": "smart", "stream": true, "input": "Xin chào"}'
```

### Python (openai SDK)

```python
import os

from openai import OpenAI

client = OpenAI(
    api_key=os.environ["INFERENCE_API_KEY"],
    base_url=os.environ["INFERENCE_API_BASE"],  # ví dụ https://your-vela-host/v1
)

print([m.id for m in client.models.list().data])

stream = client.chat.completions.create(
    model="smart",
    stream=True,
    messages=[{"role": "user", "content": "Đếm từ 1 đến 5"}],
)
for chunk in stream:
    if chunk.choices and chunk.choices[0].delta.content:
        print(chunk.choices[0].delta.content, end="")

stream = client.responses.create(model="smart", input="Xin chào", stream=True)
for event in stream:
    if event.type == "response.output_text.delta":
        print(event.delta, end="")
```

Tool call (Chat Completions):

```python
tools = [{
    "type": "function",
    "function": {
        "name": "get_weather",
        "description": "Thời tiết theo thành phố",
        "parameters": {
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"],
        },
    },
}]

first = client.chat.completions.create(
    model="smart",
    tools=tools,
    messages=[{"role": "user", "content": "Hà Nội hôm nay thế nào?"}],
)
call = first.choices[0].message.tool_calls[0]

second = client.chat.completions.create(
    model="smart",
    tools=tools,
    messages=[
        {"role": "user", "content": "Hà Nội hôm nay thế nào?"},
        first.choices[0].message,
        {"role": "tool", "tool_call_id": call.id, "content": "28C, nắng"},
    ],
)
print(second.choices[0].message.content)
```

Một số model (Gemini) gắn chữ ký vào tool call, trả ở `extra_content.google.thought_signature` của phần tử `tool_calls` (hoặc của item `function_call` với Responses). Gửi lại tool call nguyên vẹn như ví dụ trên; bỏ trường này thì model từ chối lượt sau.

### Node (openai SDK)

```js
import OpenAI from "openai";

const client = new OpenAI({
  apiKey: process.env.INFERENCE_API_KEY,
  baseURL: process.env.INFERENCE_API_BASE, // ví dụ https://your-vela-host/v1
});

const models = await client.models.list();
console.log(models.data.map((m) => m.id));

const stream = await client.chat.completions.create({
  model: "smart",
  stream: true,
  messages: [{ role: "user", content: "Đếm từ 1 đến 5" }],
});
for await (const chunk of stream) {
  process.stdout.write(chunk.choices[0]?.delta?.content ?? "");
}

const response = await client.responses.create({
  model: "smart",
  input: "Xin chào",
});
console.log(response.output_text);
```

## 5. Mã lỗi

Mọi lỗi trả JSON theo kiểu OpenAI: `{"error": {"message", "type", "code", "param"}}`. Mọi response có header `x-request-id`. `message` không chứa text thô của upstream, đường dẫn hay secret.

| HTTP | `type` | `code` | Khi nào |
|---|---|---|---|
| 401 | `authentication_error` | `invalid_api_key` | Thiếu, sai, tắt hoặc đã thu hồi key; nhiều header Authorization |
| 400 | `invalid_request_error` | `invalid_request` | Body không phải JSON, thiếu field hoặc sai kiểu (`param` là field) |
| 400 | `invalid_request_error` | `unsupported_parameter` | Tham số không hỗ trợ (ví dụ `n > 1`, `previous_response_id`, `store: true`) |
| 400 | `invalid_request_error` | `unsupported_content` | Ảnh hoặc phần content không phải text |
| 400 | `invalid_request_error` | `unsupported_tool` | Tool built-in của Responses (`web_search`, `file_search`, ...) |
| 404 | `invalid_request_error` | `model_not_found` | Không có Gateway Model nào khớp (kể cả tên trần) |
| 413 | `invalid_request_error` | `request_too_large` | Body vượt 4 MiB |
| 429 | `rate_limit_error` | `rate_limited` | Hết chỗ đồng thời cho `/v1` (mục 5.1); mọi account của pool đang cooldown; upstream trả 429. Có `Retry-After` khi biết số giây |
| 503 | `server_error` | `model_unavailable` | Runtime của model chưa sẵn sàng; model bị tắt hoặc xoá giữa lúc resolve và lúc gọi; upstream từ chối request (4xx khác); account của gateway cần đăng nhập lại; `limits.llm_concurrency = 1`, khi `/v1` không bao giờ có chỗ |
| 502 | `server_error` | `upstream_error` | Pool không còn account nào dùng được; upstream 5xx, lỗi mạng; stream bị cắt trước khi upstream báo xong; vượt giới hạn thời gian của model (mục 5.2) |
| 500 | `server_error` | `internal_error` | Lỗi nội bộ |

`Retry-After` là số giây cooldown còn lại của account, ngắn nhất trong các account của pool. Client chờ đúng số giây đó rồi thử lại. Lỗi 429 không có `Retry-After` thì backoff theo cách thông thường. Lỗi 503 `model_unavailable` không có `Retry-After`: thử lại không giúp gì cho đến khi server hoặc account được sửa.

Quy tắc khi stream:

- Lỗi xảy ra **trước byte đầu tiên** được trả đúng HTTP status và JSON lỗi như trên.
- Lỗi xảy ra **sau byte đầu tiên** không đổi status (vẫn 200). Chat Completions gửi một frame `data:` chứa JSON lỗi (cùng dạng `{"error": ...}`), rồi `data: [DONE]`. Responses gửi event `response.failed` có `response.error {code, message}`. Client phải đọc đến hết stream để biết kết quả.

### 5.1. Giới hạn đồng thời

Toàn server có `limits.llm_concurrency` chỗ cho LLM (mặc định **2**). Các chỗ này dùng chung cho mọi Gateway Model và mọi LLM provider khác. Voice luôn giữ một chỗ, nên `/v1` chỉ dùng phần còn lại:

- Số stream `/v1` đang chạy cùng lúc trên **cả server** tối đa là `llm_concurrency - 1`. Với mặc định, chỉ có **một** stream `/v1` tại một thời điểm, cho mọi model cộng lại.
- Một Voice LLM call đang chạy hoặc đang chờ chỗ làm `/v1` nhận `429 rate_limited`, kể cả khi `/v1` chưa có stream nào.
- Một stream `/v1` đang mở làm Voice còn một chỗ thay vì hai. Voice vẫn vào ngay chỗ đó.
- Stream giữ chỗ tới khi kết thúc, hoặc tới khi client ngắt kết nối.
- Với `limits.llm_concurrency = 1`, Voice dùng hết quota và `/v1` không bao giờ có chỗ. Mọi request nhận `503 model_unavailable`.

Cách tăng: đặt `limits.llm_concurrency = 3` (hoặc cao hơn) trong `config.toml`, rồi khởi động lại server. Khi đó `/v1` có `llm_concurrency - 1` chỗ và Voice vẫn giữ một chỗ. Giá trị này cũng nới quota của mọi LLM provider khác trên server. Khi `api.inference_api_enabled = true` mà `llm_concurrency < 3`, server ghi một cảnh báo lúc khởi động.

### 5.2. Giới hạn thời gian của một stream

Mỗi Gateway Model có ba giới hạn trong dòng cấu hình: `first_byte` (chờ byte đầu tiên, tính cả lúc mở kết nối upstream), `idle` (khoảng lặng tối đa giữa hai sự kiện) và `max_total` (tổng thời gian của một request). Không đặt giá trị thì dùng profile Standard: 120 s, 90 s và 600 s.

Khi vượt một giới hạn, server dừng stream và báo `upstream_error`, theo quy tắc ở trên: trước byte đầu tiên là HTTP `502`, sau đó là frame lỗi rồi `[DONE]`. Mọi sự kiện từ upstream đều reset `idle`, kể cả sự kiện không có chữ. Vì vậy một upstream vẫn gửi sự kiện đều đặn không bị cắt trước `max_total`.

## 6. Giới hạn của bản này

- **Không hỗ trợ ảnh** trong message (`image_url`, `input_image`); trả 400 `unsupported_content`.
- **Responses là stateless.** Không có `store`, `previous_response_id`, và client phải gửi lại toàn bộ lịch sử hội thoại.
- **Không có** `/v1/embeddings`, `/v1/audio/transcriptions`, `/v1/audio/translations`, `/v1/images/*`, `/v1/completions` cũ, files, batches, assistants.
- **Không failover sang model khác.** Alias và Model Ref trỏ đúng một Gateway Model; lỗi được trả thẳng cho client. Việc chuyển tài khoản trong pool của vendor vẫn xảy ra như với mọi lời gọi gateway.
- **Không có quota theo key.** Không có rate limit hay hạn mức token riêng cho từng key; key toàn quyền trên tài nguyên pool.
- Usage được ghi theo key và model theo giờ, xem trên Admin Web (**Inference API → Usage**) hoặc `GET /api/admin/inference-api/usage`.

## 7. Bảo mật

- Coi key như mật khẩu. Đặt trong biến môi trường hoặc secret manager, không commit vào repo.
- Đặt tên key theo thiết bị hoặc ứng dụng để dễ thu hồi.
- Chỉ gửi qua HTTPS khi không chạy trong mạng nội bộ tin cậy.
- Database Backup Bundle không chứa key. Database Snapshot chỉ chứa hash của key.

## 8. Tham số sinh theo request

Client gửi được ba tham số. Server gộp chúng với giá trị của Gateway Model (`llm_gateway_models`) bằng `effective_generation`:

| Tham số client | Chat Completions | Responses | Gộp với Gateway Model |
|---|---|---|---|
| Số token tối đa | `max_completion_tokens`, nếu không có thì `max_tokens` | `max_output_tokens` | Lấy giá trị nhỏ hơn giữa giá trị client gửi, `max_tokens` và `context_limit_tokens` của model |
| Nhiệt độ | `temperature` (0–2) | `temperature` (0–2) | Đổi sang phần trăm, tối đa 200; không gửi thì dùng giá trị của model |
| Mức reasoning | `reasoning_effort` | `reasoning.effort` | Chỉ nhận `low`, `medium`, `high`; giá trị khác bị bỏ qua và dùng giá trị của model |

Giá trị sai kiểu (ví dụ `max_tokens: 0`, `temperature: 3`) trả `400 invalid_request` với `param` là tên field.

## 9. Luồng xử lý bên trong

Luồng từ `/v1` xuống wire của vendor, các invariant, bảng lỗi theo từng tầng và kế hoạch sửa nằm ở [Provider `gateway:<ref>`: luồng hiện tại và kế hoạch triển khai](../gateway-provider-implementation.md).

## 10. Speech

`POST /v1/audio/speech` đọc văn bản và gửi audio dần, câu đầu tới trước khi các câu sau tổng hợp xong.

```bash
curl -N -s "$INFERENCE_API_BASE/audio/speech" \
  -H "Authorization: Bearer $INFERENCE_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"model": "tts", "input": "Xin chào. Hôm nay trời đẹp.", "response_format": "wav"}' \
  -o speech.wav
```

| Trường | Bắt buộc | Quy tắc |
|---|---|---|
| `model` | có | `tts/<provider key>` cho một TTS provider đang bật; `tts` hoặc `tts-1` cho provider TTS mặc định của server |
| `input` | có | Tối đa 4096 ký tự, có ít nhất một chữ hoặc số |
| `response_format` | có | `wav` hoặc `pcm`. **Chưa hỗ trợ `mp3`**, là mặc định của wire format, nên thiếu trường này trả 400 |
| `voice` | không | ID giọng của provider, hoặc `female`/`male`. Thiếu, `default` hoặc `alloy`: giọng trong cấu hình provider. Giọng khác: 400 |
| `stream_format` | không | Chỉ `audio` |
| `speed` | không | Chỉ `1.0` |
| `instructions` | không | Có nội dung thì 400 |

- Audio là PCM 16-bit mono 24 kHz. `pcm` không có header. Header `wav` ghi độ dài `0xFFFFFFFF` vì server gửi header trước khi biết độ dài.
- Lỗi trước khi có audio trả JSON như mục 5. Lỗi sau đó ngắt kết nối giữa chừng: client nhận lỗi đọc body, không phải một file ngắn.
- `429 rate_limited`: TTS đang bận. `503 model_unavailable`: provider chưa sẵn sàng, hoặc pool TTS chỉ có một worker, khi đó worker luôn dành cho Voice.
- Voice được ưu tiên giữa hai câu, nên audio có thể khựng khi có Voice Session. Muốn nhiều request cùng lúc, tăng cả `limits.tts_concurrency` và `workers.tts.max_workers`.
- Một request kéo dài tối đa 600 giây, tính cả lúc client không đọc.
- Usage ghi số ký tự đã tổng hợp (`input_characters`). Nội dung `input` không được ghi log.
